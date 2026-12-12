---
Status: accepted
---

# Independent Data Directory and Clash Verge Importer

Rclash stores its own state and configurations in OS-standard independent directories (`~/Library/Application Support/Rclash`, `%APPDATA%\Rclash`, and `$XDG_CONFIG_HOME/rclash` / `$XDG_DATA_HOME/rclash`) using `schema_version = 1` TOML metadata (`preferences.toml`, `profiles.toml`), rather than sharing Clash Verge Rev's directory. Co-writing Clash Verge Rev's files would risk lock contention, silent schema conflicts, and destructive mutations during Phase 1/2 transitions.

## Considered Options

- **Co-write Clash Verge Rev's `verge.yaml` and `profiles.yaml`**: Instant zero-copy sharing, but creates severe multi-writer race conditions and locks Rclash to upstream private schemas.

## Consequences

- A read-only one-click `ClashVergeImporter` (with an optional folder picker for portable installations) imports `remote` subscriptions, `local` YAML profiles, `merge` and `script` overrides, `rules`/`proxies`/`groups` chain items (converted into ordered Merge overrides), active profile selection, core runtime settings (`mixed-port`, `allow-lan`, `ipv6`, `log-level`, `enable_tun_mode`, `enable_system_proxy`), and existing GeoDB files without writing to the source directory.
- Unsupported Clash Verge features (WebDAV credentials, global OS hotkeys, Verge CSS theme overrides) are explicitly skipped and reported in an import summary.
- `preferences.toml` and `profiles.toml` are written atomically with `0600` permissions on Unix and owner-only DACLs on Windows; secrets and subscription token URLs are redacted from logs.
- Launching `ManagedCoreBackend` runs a pre-flight port/TUN collision check (detecting active Clash Verge or `mixed-port` conflicts) before spawning `mihomo`.
