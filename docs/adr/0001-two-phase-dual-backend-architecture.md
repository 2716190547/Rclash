---
Status: accepted
---

# Two-Phase Dual-Backend Architecture

We abstract core interactions behind `CoreBackend` and `BackendCapabilities` in `rclash_core` so Phase 1 connects to an external or local Mihomo core while Phase 2 introduces `ManagedCoreBackend` as a standalone Clash Verge Rev replacement. This lets us validate the full GPUI frontend against live traffic and nodes immediately without blocking on privileged TUN services or subscription pipelines, while keeping a clean boundary between external controllers and owned runtimes.

## Considered Options

- **UI-only controller**: Permanently rely on an external Mihomo daemon. Rejected because the goal is a standalone desktop client without requiring Clash Verge Rev.
- **Phase-1-all-in standalone client**: Build core lifecycle, subscriptions, overrides, system proxy, and `rclash_service` before any UI milestone. Rejected due to slower feedback on UX and higher upfront integration risk.

## Consequences

`BackendCapabilities` enforces a strict 3-mode UI and Tray contract:

- **Local External** (e.g., auto-discovered Clash Verge socket): `can_manage_profiles = false`, `can_control_sysproxy = false`, `can_control_tun = false`, and `allow_runtime_config_patch = false` by default so Rclash never mutates OS proxy settings or drifts from `verge.yaml`.
- **Remote External** (e.g., NAS/router HTTP controller): `is_remote = true`, `allow_runtime_config_patch = true`, System Proxy hidden, and Profile management disabled.
- **Managed Core** (Phase 2): All capabilities active.
