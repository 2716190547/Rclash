//! Desktop proxy settings are scoped to the logged-in user's session.
use super::{
    LinuxDesktopProxyKind as Desktop, NicProxySnapshot, OsSystemProxyDriver, SystemProxyDriver,
};
use gio::{prelude::*, Settings, SettingsBackend, SettingsSchemaSource};
use rclash_core::CoreError;
use serde::{Deserialize, Serialize};
use std::process::Command;

const GNOME: &str = "gnome-proxy";
const KDE: &str = "kde-kioslaverc";

/// Old backups carry only the manual flag. Keep the actual desktop mode and
/// distinguish absent KConfig keys from explicitly empty values in new backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinuxProxySettings {
    Gnome {
        mode: String,
    },
    Kde {
        proxy_type: Option<String>,
        reversed: Option<String>,
        http_present: bool,
        https_present: bool,
    },
}

fn gnome_schema_available() -> bool {
    SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.system.proxy", true))
        .is_some()
}

fn gnome(backend: Option<&SettingsBackend>) -> Result<Settings, CoreError> {
    // Settings::new aborts the process on a missing schema (e.g. minimal desktops).
    let schema = SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.system.proxy", true))
        .ok_or_else(|| {
            CoreError::Transport(
                "Install gsettings-desktop-schemas to control the GNOME proxy".into(),
            )
        })?;
    Ok(Settings::new_full(&schema, backend, None))
}

fn gnome_matches(settings: &Settings, host: &str, port: u16) -> bool {
    settings.string("mode").as_str() == "manual"
        && ["http", "https", "socks"].iter().all(|name| {
            let child = settings.child(name);
            child.string("host").as_str().eq_ignore_ascii_case(host)
                && child.int("port") == i32::from(port)
        })
}

fn gnome_snapshot(settings: &Settings) -> NicProxySnapshot {
    let mode = settings.string("mode").to_string();
    let enabled = mode == "manual";
    let http = settings.child("http");
    let https = settings.child("https");
    let socks = settings.child("socks");
    NicProxySnapshot {
        interface_name: GNOME.into(),
        http_enabled: enabled,
        http_server: http.string("host").to_string(),
        http_port: http.int("port") as u16,
        https_enabled: enabled,
        https_server: https.string("host").to_string(),
        https_port: https.int("port") as u16,
        socks_enabled: enabled,
        socks_server: socks.string("host").to_string(),
        socks_port: socks.int("port") as u16,
        bypass_domains: settings
            .strv("ignore-hosts")
            .iter()
            .map(ToString::to_string)
            .collect(),
        linux: Some(LinuxProxySettings::Gnome { mode }),
    }
}

fn write_gnome(
    settings: Settings,
    mode: &str,
    endpoints: Option<[(&str, u16); 3]>,
    bypass: Option<&[String]>,
) -> Result<(), CoreError> {
    let failed = |err| CoreError::Transport(format!("GNOME proxy settings: {err}"));
    // Child settings inherit the delayed backend. Commit the mode, endpoints
    // and exclusions together, leaving the user's PAC URL untouched.
    settings.delay();
    if let Some(endpoints) = endpoints {
        for (name, (host, port)) in ["http", "https", "socks"].into_iter().zip(endpoints) {
            let child = settings.child(name);
            child.set_string("host", host).map_err(failed)?;
            child.set_int("port", i32::from(port)).map_err(failed)?;
        }
    }
    if let Some(list) = bypass {
        settings.set_strv("ignore-hosts", list).map_err(failed)?;
    }
    settings.set_string("mode", mode).map_err(failed)?;
    settings.apply();
    Settings::sync();
    if settings.string("mode").as_str() != mode
        || endpoints.is_some_and(|entries| {
            ["http", "https", "socks"]
                .into_iter()
                .zip(entries)
                .any(|(name, (host, port))| {
                    let child = settings.child(name);
                    child.string("host").as_str() != host || child.int("port") != i32::from(port)
                })
        })
        || bypass.is_some_and(|list| {
            settings
                .strv("ignore-hosts")
                .iter()
                .map(|v| v.as_str())
                .ne(list.iter().map(String::as_str))
        })
    {
        return Err(CoreError::Transport(
            "GNOME proxy settings did not persist".into(),
        ));
    }
    Ok(())
}

fn restore_gnome(settings: Settings, prev: Option<&NicProxySnapshot>) -> Result<(), CoreError> {
    let Some(n) = prev else {
        return write_gnome(settings, "none", None, None);
    };
    let mode = match &n.linux {
        Some(LinuxProxySettings::Gnome { mode }) => mode.as_str(),
        _ if n.http_enabled => "manual",
        _ => "none",
    };
    let endpoints = [
        (n.http_server.as_str(), n.http_port),
        (n.https_server.as_str(), n.https_port),
        (n.socks_server.as_str(), n.socks_port),
    ];
    // The old CLI parser could store the empty GVariant array as a literal item.
    let bypass = if n.linux.is_none()
        && matches!(n.bypass_domains.as_slice(), [item] if item == "@as [" || item == "@as []")
    {
        &[][..]
    } else {
        n.bypass_domains.as_slice()
    };
    write_gnome(settings, mode, Some(endpoints), Some(bypass))
}

fn kconfig(command: &str, key: &str, args: &[&str]) -> Result<String, CoreError> {
    let run = |version: u8| {
        Command::new(format!("{command}{version}"))
            .args([
                "--file",
                "kioslaverc",
                "--group",
                "Proxy Settings",
                "--key",
                key,
            ])
            .args(args)
            .output()
    };
    let out = match run(6) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => run(5)?,
        result => result?,
    };
    if !out.status.success() {
        return Err(CoreError::Transport(format!(
            "{command} {key}: {}",
            out.status
        )));
    }
    let mut value = String::from_utf8(out.stdout)
        .map_err(|_| CoreError::Transport(format!("Invalid KConfig value for {key}")))?;
    if value.ends_with('\n') {
        value.pop();
    }
    Ok(value)
}

fn kde_get(key: &str) -> Result<Option<String>, CoreError> {
    const ABSENT: &str = "__RCLASH_MISSING_KCONFIG_KEY__";
    let value = kconfig("kreadconfig", key, &["--default", ABSENT])?;
    if value == ABSENT && kconfig("kreadconfig", key, &[])?.is_empty() {
        return Ok(None);
    }
    Ok(Some(value))
}

fn kde_snapshot(
    kde_get: impl Fn(&str) -> Result<Option<String>, CoreError>,
) -> Result<NicProxySnapshot, CoreError> {
    let proxy_type = kde_get("ProxyType")?;
    let enabled = proxy_type.as_deref() == Some("1");
    let http = kde_get("httpProxy")?;
    let https = kde_get("httpsProxy")?;
    let bypass = kde_get("NoProxyFor")?;
    Ok(NicProxySnapshot {
        interface_name: KDE.into(),
        linux: Some(LinuxProxySettings::Kde {
            proxy_type,
            reversed: kde_get("ReversedException")?,
            http_present: http.is_some(),
            https_present: https.is_some(),
        }),
        http_enabled: enabled,
        http_server: http.unwrap_or_default(),
        http_port: 0,
        https_enabled: enabled,
        https_server: https.unwrap_or_default(),
        https_port: 0,
        socks_enabled: false,
        socks_server: String::new(),
        socks_port: 0,
        // [] represents a missing key, [""] an explicit empty value.
        bypass_domains: bypass
            .as_deref()
            .map(|list| list.split(',').map(str::to_owned).collect())
            .unwrap_or_default(),
    })
}

fn restore_snapshot_entries(
    snapshot: &[NicProxySnapshot],
    mut restore_gnome: impl FnMut(&NicProxySnapshot) -> Result<(), CoreError>,
    mut restore_kde: impl FnMut(&NicProxySnapshot) -> Result<(), CoreError>,
) -> Result<(), CoreError> {
    for nic in snapshot {
        match nic.interface_name.as_str() {
            GNOME => restore_gnome(nic)?,
            KDE => restore_kde(nic)?,
            _ => {
                return Err(CoreError::Serialization(
                    "Unknown desktop proxy backup".into(),
                ))
            }
        }
    }
    Ok(())
}

fn write_kde(entries: &[(&str, Option<&str>)]) -> Result<(), CoreError> {
    for &(key, value) in entries {
        match value {
            Some(value) => kconfig("kwriteconfig", key, &["--", value])?,
            None => kconfig("kwriteconfig", key, &["--delete"])?,
        };
    }
    // kwriteconfig can report success on an ignored write. Keep the recovery
    // lock until every key has its requested value.
    for &(key, expected) in entries {
        if kde_get(key)?.as_deref() != expected {
            return Err(CoreError::Transport(format!(
                "KDE proxy setting {key} did not persist"
            )));
        }
    }
    // Notify KIO once after the last key, also on Plasma 5 without --notify.
    if let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        let _ = bus.emit_signal(
            None,
            "/KIO/Scheduler",
            "org.kde.KIO.Scheduler",
            "reparseSlaveConfiguration",
            Some(&("",).to_variant()),
        );
        let _ = bus.flush_sync(gio::Cancellable::NONE);
    }
    Ok(())
}

fn restore_kde(
    prev: Option<&NicProxySnapshot>,
    write_kde: impl FnOnce(&[(&str, Option<&str>)]) -> Result<(), CoreError>,
) -> Result<(), CoreError> {
    let Some(n) = prev else {
        return write_kde(&[("ProxyType", Some("0"))]);
    };
    let bypass = n.bypass_domains.join(",");
    if let Some(LinuxProxySettings::Kde {
        proxy_type,
        reversed,
        http_present,
        https_present,
    }) = &n.linux
    {
        write_kde(&[
            ("httpProxy", http_present.then_some(n.http_server.as_str())),
            (
                "httpsProxy",
                https_present.then_some(n.https_server.as_str()),
            ),
            (
                "NoProxyFor",
                (!n.bypass_domains.is_empty()).then_some(bypass.as_str()),
            ),
            ("ReversedException", reversed.as_deref()),
            ("ProxyType", proxy_type.as_deref()),
        ])
    } else {
        // Legacy versions only changed these three keys.
        write_kde(&[
            ("httpProxy", Some(&n.http_server)),
            ("httpsProxy", Some(&n.https_server)),
            ("ProxyType", Some(if n.http_enabled { "1" } else { "0" })),
        ])
    }
}

impl SystemProxyDriver for OsSystemProxyDriver {
    fn needs_shell_export_fallback(&self) -> bool {
        Self::detect_linux_desktop() == Desktop::TilingWmFallback
    }

    fn capture_snapshot(&self) -> Result<Vec<NicProxySnapshot>, CoreError> {
        match Self::detect_linux_desktop() {
            Desktop::Gnome => Ok(vec![gnome_snapshot(&gnome(None)?)]),
            Desktop::Kde => {
                let mut snapshots = vec![kde_snapshot(kde_get)?];
                // Firefox/Zen and other GSettings consumers also need the proxy
                // on KDE. Capture their previous state alongside kioslaverc.
                if gnome_schema_available() {
                    snapshots.push(gnome_snapshot(&gnome(None)?));
                }
                Ok(snapshots)
            }
            Desktop::TilingWmFallback => Ok(Vec::new()),
        }
    }

    fn apply_proxy(&self, host: &str, port: u16, bypass: &[String]) -> Result<(), CoreError> {
        match Self::detect_linux_desktop() {
            Desktop::Gnome => write_gnome(
                gnome(None)?,
                "manual",
                Some([(host, port); 3]),
                Some(bypass),
            ),
            Desktop::Kde => {
                let url = format!("http://{host}:{port}");
                write_kde(&[
                    ("httpProxy", Some(&url)),
                    ("httpsProxy", Some(&url)),
                    ("NoProxyFor", Some(&bypass.join(","))),
                    ("ReversedException", Some("false")),
                    ("ProxyType", Some("1")),
                ])?;
                if gnome_schema_available() {
                    write_gnome(
                        gnome(None)?,
                        "manual",
                        Some([(host, port); 3]),
                        Some(bypass),
                    )?;
                }
                Ok(())
            }
            Desktop::TilingWmFallback => Ok(()),
        }
    }

    fn restore_snapshot(&self, snapshot: &[NicProxySnapshot]) -> Result<(), CoreError> {
        if snapshot.is_empty() {
            return match Self::detect_linux_desktop() {
                Desktop::Gnome => restore_gnome(gnome(None)?, None),
                Desktop::Kde => {
                    restore_kde(None, write_kde)?;
                    if gnome_schema_available() {
                        write_gnome(gnome(None)?, "none", None, None)?;
                    }
                    Ok(())
                }
                Desktop::TilingWmFallback => Ok(()),
            };
        }
        // A user can switch desktops between a crash and the next launch.
        // Restore the backends captured in the backup, never unrelated keys.
        restore_snapshot_entries(
            snapshot,
            |nic| restore_gnome(gnome(None)?, Some(nic)),
            |nic| restore_kde(Some(nic), write_kde),
        )
    }

    fn is_enabled(&self) -> Result<bool, CoreError> {
        match Self::detect_linux_desktop() {
            Desktop::Gnome => Ok(gnome(None)?.string("mode").as_str() == "manual"),
            Desktop::Kde => {
                if kde_get("ProxyType")?.as_deref() != Some("1") {
                    return Ok(false);
                }
                if gnome_schema_available() {
                    Ok(gnome(None)?.string("mode").as_str() == "manual")
                } else {
                    Ok(true)
                }
            }
            Desktop::TilingWmFallback => Ok(false),
        }
    }

    fn matches_proxy(&self, host: &str, port: u16) -> Result<bool, CoreError> {
        match Self::detect_linux_desktop() {
            Desktop::Gnome => Ok(gnome_matches(&gnome(None)?, host, port)),
            Desktop::Kde => {
                let expected = format!("http://{host}:{port}");
                Ok(kde_get("ProxyType")?.as_deref() == Some("1")
                    && kde_get("httpProxy")?.is_some_and(|v| v.eq_ignore_ascii_case(&expected))
                    && kde_get("httpsProxy")?.is_some_and(|v| v.eq_ignore_ascii_case(&expected))
                    && (!gnome_schema_available() || gnome_matches(&gnome(None)?, host, port)))
            }
            Desktop::TilingWmFallback => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_restores_pac_and_inactive_manual_values() {
        let backend = gio::memory_settings_backend_new();
        let settings = || gnome(Some(&backend));
        let Ok(original) = settings() else { return }; // Optional desktop schema.
        original.set_string("mode", "auto").unwrap();
        original
            .set_string("autoconfig-url", "https://example.org/proxy.pac")
            .unwrap();
        original
            .child("http")
            .set_string("host", "old.example")
            .unwrap();
        original
            .set_strv("ignore-hosts", Vec::<String>::new())
            .unwrap();
        let before = gnome_snapshot(&original);
        let json = serde_json::to_string(&before).unwrap();
        write_gnome(
            settings().unwrap(),
            "manual",
            Some([("127.0.0.1", 7890); 3]),
            Some(&["localhost".into(), "a,b".into()]),
        )
        .unwrap();
        assert!(gnome_snapshot(&original).http_enabled);
        restore_gnome(
            settings().unwrap(),
            Some(&serde_json::from_str(&json).unwrap()),
        )
        .unwrap();
        assert_eq!(gnome_snapshot(&original), before);
        assert_eq!(
            original.string("autoconfig-url").as_str(),
            "https://example.org/proxy.pac"
        );
    }

    #[test]
    fn restore_dispatches_every_captured_linux_backend() {
        let entry = |interface_name: &str| NicProxySnapshot {
            interface_name: interface_name.into(),
            http_enabled: false,
            http_server: String::new(),
            http_port: 0,
            https_enabled: false,
            https_server: String::new(),
            https_port: 0,
            socks_enabled: false,
            socks_server: String::new(),
            socks_port: 0,
            bypass_domains: Vec::new(),
            linux: None,
        };
        let snapshots = vec![entry(KDE), entry(GNOME)];
        let mut restored_gnome = false;
        let mut restored_kde = false;
        restore_snapshot_entries(
            &snapshots,
            |_| {
                restored_gnome = true;
                Ok(())
            },
            |_| {
                restored_kde = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(restored_gnome && restored_kde);
        assert!(restore_snapshot_entries(&[entry("unknown")], |_| Ok(()), |_| Ok(())).is_err());
    }

    #[test]
    fn kde_round_trips_automatic_mode_absent_and_empty_keys() {
        let values = [
            ("httpProxy", None),
            ("httpsProxy", Some("")),
            ("NoProxyFor", Some("localhost, *.corp,internal")),
            ("ReversedException", Some("true")),
            ("ProxyType", Some("2")),
        ];
        let before = kde_snapshot(|key| {
            Ok(values
                .iter()
                .find(|(k, _)| *k == key)
                .unwrap()
                .1
                .map(str::to_owned))
        })
        .unwrap();
        assert!(!before.http_enabled);
        restore_kde(Some(&before), |entries| {
            assert_eq!(entries, &values);
            Ok(())
        })
        .unwrap();
        let mut legacy = serde_json::to_value(before).unwrap();
        legacy.as_object_mut().unwrap().remove("linux");
        let legacy = serde_json::from_value(legacy).unwrap();
        restore_kde(Some(&legacy), |entries| {
            assert_eq!(entries.len(), 3);
            assert_eq!(entries.last(), Some(&("ProxyType", Some("0"))));
            Ok(())
        })
        .unwrap();
    }
}
