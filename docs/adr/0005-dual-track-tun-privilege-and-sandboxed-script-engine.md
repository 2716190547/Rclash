---
Status: accepted
---

# Dual-Track TUN Privilege and Sandboxed Script Engine

Phase 2 separates privilege-free System Proxy operation from elevated TUN mode via a dual-track model (`rclash_service` + non-service fallback), and isolates Clash Verge-compatible JavaScript overrides (`function main(config, profileName)`) inside a tiny headless pure-Rust binary (`rclash_script_runner`) using `boa_engine 0.22` + `boa_runtime 0.22`. Running normal traffic unprivileged minimizes attack surface while still enabling passwordless TUN and safe execution of untrusted or buggy user scripts.

## Considered Options

- **Always run the core as a privileged service**: Unnecessary root/SYSTEM exposure for users who only use System Proxy.
- **In-process JS evaluation or `rquickjs` C bindings**: In-process evaluation risks freezing or OOMing the GPUI UI process (especially since macOS ignores `RLIMIT_AS`); `rquickjs` introduces cross-platform C toolchain friction.

## Consequences

- **`rclash_service` security boundary**:
  - Executes `mihomo` strictly from root/SYSTEM-owned non-user-writable storage (custom binaries require one-time elevated install), verified via `fexecve`/fd checks on Linux and root/Admin ACL + SHA-256 on macOS/Windows.
  - Copies validated `runtime_config.yaml` and GeoDBs into a root/SYSTEM-owned per-user `-d` runtime directory, eliminating post-launch user symlink TOCTOU attacks.
  - Sanitizes all path-bearing YAML keys (`proxy-providers`, `rule-providers`, `external-ui`, `tls`, `listeners`, `tunnels`, `geox-url` `file://`), strips/overrides `external-controller-unix`/`pipe`, and rejects non-loopback controllers without a secret.
  - Authenticates callers via `SO_PEERCRED` (Linux), `LOCAL_PEERCRED`/`getpeereid` (macOS), or Windows pipe DACL + `ImpersonateNamedPipeClient` SID, using a persistent IPC session whose EOF immediately stops the core on GUI crash and restores System Proxy accurately per OS (macOS `networksetup`, Windows `HKEY_USERS\<client-SID>`, Linux core-stop + next-launch `sysproxy_dirty.lock` recovery).
  - Non-service Linux fallback uses `setcap 'cap_net_admin,cap_net_bind_service,cap_net_raw=+ep'` with `pkexec`/service-install fallback on `nosuid`.
- **`rclash_script_runner` sandbox**:
  - Zero GUI linkage; enforces a `256 MiB` hard heap cap identically on macOS, Linux, and Windows via a custom counting `#[global_allocator]` (plus `RuntimeLimits`, `5s` kill timeout, and OS job/rlimit defense-in-depth).
  - Exposes captured `Console` logs and pure shims (`structuredClone`, `atob`/`btoa`) with zero filesystem/network/env APIs; expands YAML `<<` merge keys via `apply_merge()` prior to JS evaluation, validates output with `mihomo -t`, and rolls back to `runtime_config.last_good.yaml` on error.
