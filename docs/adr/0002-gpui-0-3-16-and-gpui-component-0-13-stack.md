---
Status: superseded
---

# GPUI 0.3.16 and gpui-component 0.13.0 Stack

> Historical desktop baseline. The beta packages have used Rune since beta.5. Commit `72ae3ed` removed the GPUI crate and the vendored Mark UI tree. See the [current architecture](../specs/rust-rune.md).

Rclash pins `gpui-pre = 0.3.16`, `gpui-pre-platform = 0.3.16`, `gpui-component = 0.13.0` (`default-features = false`, `features = ["gpui-pre", "tree-sitter-yaml", "tree-sitter-javascript", "tree-sitter-diff"]`), `gpui-base = 0.13.0` (`gpui-pre`), and `gpui-kit-assets = 0.13.0` (`gpui-pre`) in a repository completely independent from ZMark, directly reusing ZMark's upgraded baseline (commit `4a62b35`, including `rust-toolchain.toml` channel `1.100.0`, `[profile.*]` settings, and `test-support` dev-dependency matrix). Adopting `0.13.0` delivers `DataTable` multi-column sorting and frozen rows, `0.10–0.11` long-list scroll optimizations, the virtualized `Diff` component, `tree-sitter 0.27` low-allocation highlighting, `DialogId`, and cross-platform fixes.

## Considered Options

- **Keep an older pinned stack (`gpui-pre 0.3.12` + `gpui-component 0.9.1`)**: Lacks native `Diff`, `DataTable` sorting/frozen rows, and scroll optimizations critical for thousands of connections and rules, and would diverge from ZMark's current baseline.
- **Mix `gpui 0.3.0` with `gpui-component 0.13.0`**: Incompatible because `gpui-component 0.13.0` pins `gpui-pre = 0.3.16`.

## Consequences

- `App::open_window` is asynchronous in `gpui-pre 0.3.16` / `gpui-component 0.13.0` (returning a `Task`), reusing the async `cx.spawn` handle-storage pattern verified in ZMark commit `4a62b35`.
- `rclash_backend` runs on a dedicated 2-worker Tokio runtime owned by a `TokioBridge` GPUI `Global` with `AbortOnDropHandle` cancellation and bounded `async-channel` bridges consumed by foreground `cx.spawn` tasks (zero polling timers), preventing `there is no reactor running` panics on GPUI executors.
- CI enforces `cargo tree -d` to guarantee no duplicate `gpui` / `gpui-pre` versions enter the dependency graph.
