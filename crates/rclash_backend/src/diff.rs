use similar::TextDiff;
use std::{
    fmt::Write,
    fs::File,
    io::{self, Read},
    path::Path,
};

pub const MAX_SYNC_DIFF_BYTES: usize = 1_048_576;
pub const MAX_SYNC_DIFF_LINES: usize = 15_000;
pub const MAX_PREVIEW_HUNKS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffPreview {
    pub unified_patch: String,
    pub total_hunks: usize,
    pub shown_hunks: usize,
    pub truncated: bool,
    pub added_lines: usize,
    pub removed_lines: usize,
}

// One extra UTF-8 scalar lets compute_yaml_diff detect truncation and
// discard a partial last line without reading either file in full.
fn read_preview_input(path: &Path) -> io::Result<String> {
    const LIMIT: usize = MAX_SYNC_DIFF_BYTES + 4;
    let file = File::open(path)?;
    let mut bytes = Vec::with_capacity(file.metadata()?.len().min(LIMIT as u64) as usize);
    file.take(LIMIT as u64).read_to_end(&mut bytes)?;
    if bytes.len() == LIMIT {
        if let Err(err) = std::str::from_utf8(&bytes) {
            if err.error_len().is_none() {
                bytes.truncate(err.valid_up_to());
            }
        }
    }
    String::from_utf8(bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

pub fn preview_yaml_files(base: &Path, runtime: &Path) -> Result<DiffPreview, String> {
    let runtime =
        read_preview_input(runtime).map_err(|_| "Runtime config is unavailable".to_owned())?;
    let base =
        read_preview_input(base).map_err(|error| rclash_core::CoreError::Io(error).to_string())?;
    Ok(compute_yaml_diff(&base, &runtime))
}

/// Computes a unified diff compatible with `gpui_component::diff::DiffFile::parse`,
/// capping preview output at `MAX_PREVIEW_HUNKS` (500) hunks and flagging large inputs.
pub fn compute_yaml_diff(base_yaml: &str, runtime_yaml: &str) -> DiffPreview {
    // Bound both sides before invoking the diff algorithm, including a single huge line.
    fn preview(text: &str) -> &str {
        let end = text.len().min(MAX_SYNC_DIFF_BYTES);
        let mut offset = 0;
        for line in text.split_inclusive('\n').take(MAX_SYNC_DIFF_LINES) {
            if offset + line.len() > end {
                break;
            }
            offset += line.len();
        }
        if offset == 0 && !text.is_empty() {
            let mut cut = end;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            return &text[..cut];
        }
        &text[..offset]
    }
    let base = preview(base_yaml);
    let runtime = preview(runtime_yaml);
    let exceeds_size_guard = base.len() < base_yaml.len() || runtime.len() < runtime_yaml.len();
    let diff = TextDiff::configure()
        .timeout(std::time::Duration::from_millis(500))
        .diff_lines(base, runtime);
    let unified = diff.unified_diff();
    let mut out = String::from(
        "diff --git a/base.yaml b/runtime.yaml\n--- a/base.yaml\n+++ b/runtime.yaml\n",
    );

    let mut total_hunks = 0usize;
    let mut shown_hunks = 0usize;
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut truncated = exceeds_size_guard;

    'hunks: for hunk in unified.iter_hunks() {
        total_hunks += 1;
        if shown_hunks >= MAX_PREVIEW_HUNKS {
            truncated = true;
            continue;
        }
        let checkpoint = (out.len(), added_lines, removed_lines);
        shown_hunks += 1;
        let _ = writeln!(out, "{}", hunk.header());
        for change in hunk.iter_changes() {
            let sign = match change.tag() {
                similar::ChangeTag::Delete => {
                    removed_lines += 1;
                    '-'
                }
                similar::ChangeTag::Insert => {
                    added_lines += 1;
                    '+'
                }
                similar::ChangeTag::Equal => ' ',
            };
            let line = change.value();
            if out.len() + line.len() + 2 > MAX_SYNC_DIFF_BYTES {
                out.truncate(checkpoint.0);
                added_lines = checkpoint.1;
                removed_lines = checkpoint.2;
                shown_hunks -= 1;
                truncated = true;
                break 'hunks;
            }
            if line.ends_with('\n') {
                let _ = write!(out, "{sign}{line}");
            } else {
                let _ = writeln!(out, "{sign}{line}");
            }
        }
    }

    DiffPreview {
        unified_patch: out,
        total_hunks,
        shown_hunks,
        truncated,
        added_lines,
        removed_lines,
    }
}

#[test]
fn bounded_file_preview_matches_full_input_across_utf8_and_line_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    let runtime = dir.path().join("runtime");
    std::fs::write(&base, "a: 1\n").unwrap();
    let text = format!("a: 22\n{}", "界".repeat(MAX_SYNC_DIFF_BYTES));
    std::fs::write(&runtime, &text).unwrap();
    let prefix = read_preview_input(&runtime).unwrap();
    assert!(prefix.len() > MAX_SYNC_DIFF_BYTES && prefix.len() <= MAX_SYNC_DIFF_BYTES + 4);
    assert!(text.starts_with(&prefix));
    let preview = preview_yaml_files(&base, &runtime).unwrap();
    assert!(preview.truncated);
    assert_eq!(preview, compute_yaml_diff("a: 1\n", &text));
}
