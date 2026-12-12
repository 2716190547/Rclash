use similar::TextDiff;
use std::fmt::Write;
use tokio::task::JoinHandle;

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

/// Computes a unified diff compatible with `gpui_component::diff::DiffFile::parse`,
/// capping preview output at `MAX_PREVIEW_HUNKS` (500) hunks and flagging large inputs.
pub fn compute_yaml_diff(base_yaml: &str, runtime_yaml: &str) -> DiffPreview {
    let base_lines = base_yaml.lines().count();
    let runtime_lines = runtime_yaml.lines().count();
    let exceeds_size_guard = base_yaml.len() > MAX_SYNC_DIFF_BYTES
        || runtime_yaml.len() > MAX_SYNC_DIFF_BYTES
        || base_lines > MAX_SYNC_DIFF_LINES
        || runtime_lines > MAX_SYNC_DIFF_LINES;

    let diff = TextDiff::from_lines(base_yaml, runtime_yaml);
    let unified = diff.unified_diff();
    let mut out = String::from(
        "diff --git a/base.yaml b/runtime.yaml\n--- a/base.yaml\n+++ b/runtime.yaml\n",
    );

    let mut total_hunks = 0usize;
    let mut shown_hunks = 0usize;
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let mut truncated = exceeds_size_guard;

    for hunk in unified.iter_hunks() {
        total_hunks += 1;
        if shown_hunks >= MAX_PREVIEW_HUNKS {
            truncated = true;
            continue;
        }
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

/// Runs `compute_yaml_diff` on a blocking worker thread so large YAML diffs never stall the UI.
pub fn compute_yaml_diff_async(base_yaml: String, runtime_yaml: String) -> JoinHandle<DiffPreview> {
    tokio::task::spawn_blocking(move || compute_yaml_diff(&base_yaml, &runtime_yaml))
}
