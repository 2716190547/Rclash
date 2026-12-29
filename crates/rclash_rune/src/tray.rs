use crate::{Client, NavPage};
use rclash_core::{
    config::SupportedLocale,
    i18n::I18nStrings,
    models::{ProxyCandidates, RoutingMode},
    BackendCapabilities,
};
use rune::{MenuItem, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};
use std::{
    path::Path,
    sync::{Arc, Mutex, Weak},
};

#[cfg(target_os = "macos")]
mod speed;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TrayIconMode {
    #[default]
    Off,
    SystemProxy,
    Tun,
}

/// Official Rclash small-companion tray icon (44×44 @2x template mask on macOS, 32×32 RGBA elsewhere).
fn tray_icon_for_mode(
    mode: TrayIconMode,
    accent: [u8; 3],
    speed: Option<&[String; 2]>,
) -> TrayIcon {
    #[cfg(target_os = "macos")]
    {
        let _ = accent;
        const OFF: &[u8] = include_bytes!("../assets/tray-template-off-44.alpha");
        const SYS: &[u8] = include_bytes!("../assets/tray-template-44.alpha");
        const TUN: &[u8] = include_bytes!("../assets/tray-template-tun-44.alpha");
        let alpha = match mode {
            TrayIconMode::Off => OFF,
            TrayIconMode::SystemProxy => SYS,
            TrayIconMode::Tun => TUN,
        };
        if let Some(icon) = speed.and_then(|rows| speed::render(alpha, rows)) {
            return icon;
        }
        let mut rgba = Vec::with_capacity(alpha.len() * 4);
        for &a in alpha {
            rgba.extend_from_slice(&[0, 0, 0, a]);
        }
        TrayIcon::rgba(44, 44, rgba).template(true)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = speed;
        const OFF: &[u8] = include_bytes!("../assets/tray-color-off-32.rgba");
        const SYS: &[u8] = include_bytes!("../assets/tray-color-32.rgba");
        const TUN: &[u8] = include_bytes!("../assets/tray-color-tun-32.rgba");
        let rgba = match mode {
            TrayIconMode::Off => OFF,
            TrayIconMode::SystemProxy => SYS,
            TrayIconMode::Tun => TUN,
        };
        let mut pixels = rgba.to_vec();
        if mode != TrayIconMode::Off {
            // Rune takes straight RGBA. Keep the antialiased silhouette and
            // the transparent cutout of the TUN badge at every accent.
            for pixel in pixels.chunks_exact_mut(4) {
                if pixel[3] != 0 {
                    pixel[..3].copy_from_slice(&accent);
                }
            }
        }
        TrayIcon::rgba(32, 32, pixels)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct TraySnapshot {
    pub accent: [u8; 3],
    pub routing_mode: RoutingMode,
    pub capabilities: BackendCapabilities,
    pub connected: bool,
    pub is_reconnecting: bool,
    pub sysproxy_enabled: bool,
    pub tun_enabled: bool,
    pub mixed_port: u16,
    pub active_outbound: Option<String>,
    /// `(group_name, current_now, candidate_nodes)`.
    pub selector_groups: Vec<(String, String, ProxyCandidates)>,
    pub auto_exits: std::collections::BTreeMap<String, String>,
    pub locale: SupportedLocale,
}

impl TraySnapshot {
    pub(super) fn icon(&self, speed: Option<&[String; 2]>) -> TrayIcon {
        tray_icon_for_mode(self.icon_mode(), self.accent, speed)
    }

    fn same_icon(&self, other: &Self) -> bool {
        let mode = self.icon_mode();
        mode == other.icon_mode()
            && (cfg!(target_os = "macos")
                || mode == TrayIconMode::Off
                || self.accent == other.accent)
    }

    fn same_menu(&self, other: &Self) -> bool {
        self.locale == other.locale
            && self.routing_mode == other.routing_mode
            && self.connected == other.connected
            && self.capabilities == other.capabilities
            && self.sysproxy_enabled == other.sysproxy_enabled
            && self.tun_enabled == other.tun_enabled
            && self.selector_groups == other.selector_groups
            && self.auto_exits == other.auto_exits
    }

    pub fn icon_mode(&self) -> TrayIconMode {
        if !self.connected {
            TrayIconMode::Off
        } else if self.tun_enabled {
            TrayIconMode::Tun
        } else if self.sysproxy_enabled {
            TrayIconMode::SystemProxy
        } else {
            TrayIconMode::Off
        }
    }
}

// macOS and Windows ask synchronously before showing the menu. Some Linux
// hosts read the DBus menu without AboutToShow, so publish eagerly there.
struct FirstMenu {
    tray: Weak<Tray>,
    snapshot: Arc<TraySnapshot>,
}

pub(super) struct DesktopTray {
    pub handle: Arc<Tray>,
    pub snapshot: Arc<TraySnapshot>,
    first: Arc<Mutex<Option<FirstMenu>>>,
}

impl DesktopTray {
    pub fn new(
        initial: TraySnapshot,
        on_event: impl Fn(TrayEvent) + Send + Sync + 'static,
    ) -> Option<Self> {
        let spec = TraySpec::new("dev.rclash.app", "Rclash", initial.icon(None))
            .tooltip(build_tray_tooltip(&initial))
            .menu(build_tray_menu(&initial))
            .menu_on_primary_click(!cfg!(windows));
        let snapshot = Arc::new(initial);
        let first = Arc::new(Mutex::new(cfg!(any(target_os = "macos", windows)).then(
            || FirstMenu {
                tray: Weak::new(),
                snapshot: snapshot.clone(),
            },
        )));
        let pending = first.clone();
        let handle = Arc::new(
            Tray::new(spec, move |event| {
                if matches!(event, TrayEvent::MenuOpened) {
                    // Publish before Rune copies the items. An AppHandle update
                    // alone would arrive one opening too late on Windows.
                    let mut slot = pending.lock().unwrap();
                    if let Some(menu) = slot.take() {
                        if let Some(tray) = menu.tray.upgrade() {
                            tray.set_menu(build_tray_menu(&menu.snapshot));
                        }
                    }
                }
                on_event(event);
            })
            .ok()?,
        );
        if let Some(menu) = first.lock().unwrap().as_mut() {
            menu.tray = Arc::downgrade(&handle);
        }
        Some(Self {
            handle,
            snapshot,
            first,
        })
    }

    pub fn sync(&mut self, next: TraySnapshot, speed: Option<&[String; 2]>) {
        // Also replace equal snapshots so the tray shares the newest candidate lists.
        let prev = std::mem::replace(&mut self.snapshot, Arc::new(next));
        let next = &self.snapshot;
        let deferred = if let Some(menu) = self.first.lock().unwrap().as_mut() {
            menu.snapshot = next.clone();
            true
        } else {
            false
        };
        if !prev.same_icon(next) {
            let _ = self.handle.set_icon(next.icon(speed));
        }
        let same_menu = prev.same_menu(next);
        if same_menu
            && prev.is_reconnecting == next.is_reconnecting
            && prev.active_outbound == next.active_outbound
            && prev.mixed_port == next.mixed_port
        {
            return;
        }
        self.handle.set_tooltip(build_tray_tooltip(next));
        if !deferred && !same_menu {
            self.handle.set_menu(build_tray_menu(next));
        }
    }
}

impl Drop for DesktopTray {
    fn drop(&mut self) {
        // Finish any first-open callback before dropping the UI's strong
        // handle. On Windows dropping the last handle joins the tray thread.
        self.first.lock().unwrap().take();
    }
}

pub(super) fn build_tray_tooltip(snapshot: &TraySnapshot) -> String {
    let i18n = I18nStrings::for_locale(snapshot.locale);
    let status = if snapshot.connected {
        i18n.home_running
    } else if snapshot.is_reconnecting {
        i18n.status_reconnecting
    } else {
        i18n.home_stopped
    };
    let takeover = if !snapshot.connected {
        i18n.tray_tip_off.to_owned()
    } else if snapshot.tun_enabled && snapshot.sysproxy_enabled {
        if snapshot.mixed_port > 0 {
            format!(
                "{} (:{})",
                i18n.tray_tip_tun_and_sysproxy, snapshot.mixed_port
            )
        } else {
            i18n.tray_tip_tun_and_sysproxy.to_owned()
        }
    } else if snapshot.tun_enabled {
        i18n.tray_tun.to_owned()
    } else if snapshot.sysproxy_enabled {
        if snapshot.mixed_port > 0 {
            format!("{} (:{})", i18n.tray_system_proxy, snapshot.mixed_port)
        } else {
            i18n.tray_system_proxy.to_owned()
        }
    } else {
        i18n.tray_tip_off.to_owned()
    };

    let mut lines = vec![
        format!("Rclash · {status}"),
        format!("{}: {takeover}", i18n.tray_tip_takeover),
    ];
    if snapshot.connected {
        let mode_label = match snapshot.routing_mode {
            RoutingMode::Rule => i18n.mode_rule,
            RoutingMode::Global => i18n.mode_global,
            RoutingMode::Direct => i18n.mode_direct,
        };
        lines.push(format!("{}: {mode_label}", i18n.tray_routing_mode));
        if snapshot.routing_mode != RoutingMode::Direct {
            if let Some(outbound) = snapshot.active_outbound.as_deref().map(str::trim) {
                if !outbound.is_empty() {
                    let prefix = format!("{}: ", i18n.tray_tip_node);
                    let used = lines.iter().map(|l| l.chars().count() + 1).sum::<usize>()
                        + prefix.chars().count();
                    let budget = 120usize.saturating_sub(used);
                    if budget >= 6 {
                        let clipped: String = if outbound.chars().count() > budget {
                            let mut s: String = outbound.chars().take(budget - 1).collect();
                            s.push('…');
                            s
                        } else {
                            outbound.to_owned()
                        };
                        lines.push(format!("{prefix}{clipped}"));
                    }
                }
            }
        }
    }
    lines.join("\n")
}

pub(super) fn build_tray_menu(snapshot: &TraySnapshot) -> Vec<TrayItem> {
    let i18n = I18nStrings::for_locale(snapshot.locale);
    let mut items = vec![
        TrayItem::action("open", i18n.tray_open_window),
        TrayItem::Separator,
    ];
    if !snapshot.connected || snapshot.capabilities.allow_runtime_config_patch {
        let modes = [
            ("mode:rule", RoutingMode::Rule, i18n.mode_rule),
            ("mode:global", RoutingMode::Global, i18n.mode_global),
            ("mode:direct", RoutingMode::Direct, i18n.mode_direct),
        ]
        .into_iter()
        .map(|(id, mode, label)| TrayItem::Check {
            id: id.to_owned(),
            label: label.to_owned(),
            enabled: true,
            checked: snapshot.routing_mode == mode,
        })
        .collect();
        items.push(TrayItem::Submenu {
            label: i18n.tray_routing_mode.to_owned(),
            enabled: true,
            items: modes,
        });
    }
    if snapshot.capabilities.can_control_sysproxy {
        items.push(TrayItem::Check {
            id: "toggle:sysproxy".to_owned(),
            label: i18n.tray_system_proxy.to_owned(),
            enabled: true,
            checked: snapshot.sysproxy_enabled,
        });
    }
    if snapshot.capabilities.can_control_tun {
        items.push(TrayItem::Check {
            id: "toggle:tun".to_owned(),
            label: i18n.tray_tun.to_owned(),
            enabled: true,
            checked: snapshot.tun_enabled,
        });
    }
    if !snapshot.selector_groups.is_empty() {
        items.push(TrayItem::Separator);
        for (g_idx, (group, now, nodes)) in snapshot.selector_groups.iter().enumerate() {
            let children = nodes
                .iter()
                .enumerate()
                .map(|(n_idx, node)| TrayItem::Check {
                    id: format!("select:{g_idx}:{n_idx}"),
                    label: if node.strip_prefix(rclash_core::models::AUTO_NODE_PREFIX)
                        == Some(group.as_str())
                    {
                        match snapshot.auto_exits.get(node.as_str()) {
                            Some(exit) => format!("⚡ {} · {exit}", i18n.auto_best_node),
                            None => format!("⚡ {}", i18n.auto_best_node),
                        }
                    } else {
                        node.to_string()
                    },
                    enabled: true,
                    checked: node == now,
                })
                .collect();
            items.push(TrayItem::Submenu {
                label: group.clone(),
                enabled: true,
                items: children,
            });
        }
    }
    items.push(TrayItem::Separator);
    items.push(TrayItem::action("quit", i18n.tray_quit));
    items
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AppMenuSnapshot {
    pub locale: SupportedLocale,
    pub connected: bool,
    pub is_managed: bool,
    pub routing_mode: RoutingMode,
    pub can_change_mode: bool,
    pub can_control_sysproxy: bool,
    pub sysproxy_enabled: bool,
    pub can_control_tun: bool,
    pub tun_enabled: bool,
}

fn with_shortcut(item: MenuItem<Client>, spec: &str, keys_first: bool) -> MenuItem<Client> {
    match spec.parse() {
        Ok(shortcut) => {
            let item = item.key_equivalent(shortcut);
            if keys_first {
                item.keys_first()
            } else {
                item
            }
        }
        Err(_) => item,
    }
}

pub(super) fn build_app_menu_items(snapshot: &AppMenuSnapshot) -> Vec<MenuItem<Client>> {
    let i18n = I18nStrings::for_locale(snapshot.locale);
    let power_label = if snapshot.connected {
        if snapshot.is_managed {
            i18n.home_action_stop
        } else {
            i18n.home_action_disconnect
        }
    } else if snapshot.is_managed {
        i18n.home_action_start
    } else {
        i18n.home_action_connect
    };

    let mut items = vec![
        MenuItem::new(i18n.menu_app_open_window, super::show_window).id("app-open"),
        with_shortcut(
            MenuItem::new(i18n.menu_app_settings, |s: &mut Client, tx: &mut Tx| {
                s.navigate(NavPage::Settings);
                super::show_window(s, tx);
            })
            .id("app-settings"),
            "mod+,",
            false,
        ),
        MenuItem::new(i18n.update_check, |s: &mut Client, tx: &mut Tx| {
            s.open_settings(crate::settings::Section::About);
            super::show_window(s, tx);
            s.check_app_update();
        })
        .id("app-update"),
        // Proxy menu
        MenuItem::new(power_label, |s: &mut Client, _| s.toggle_power())
            .id("proxy-power")
            .menu(i18n.menu_proxy),
    ];

    if snapshot.can_change_mode {
        items.push(MenuItem::separator().menu(i18n.menu_proxy));
        for (id, mode, label) in [
            ("proxy-mode-rule", RoutingMode::Rule, i18n.mode_rule),
            ("proxy-mode-global", RoutingMode::Global, i18n.mode_global),
            ("proxy-mode-direct", RoutingMode::Direct, i18n.mode_direct),
        ] {
            items.push(
                MenuItem::with_action(label, move |s: &mut Client, _| s.change_mode(mode))
                    .id(id)
                    .menu(i18n.menu_proxy)
                    .checked(snapshot.routing_mode == mode),
            );
        }
    }
    if snapshot.can_control_sysproxy || snapshot.can_control_tun {
        items.push(MenuItem::separator().menu(i18n.menu_proxy));
        if snapshot.can_control_sysproxy {
            items.push(
                MenuItem::new(i18n.tray_system_proxy, |s: &mut Client, _| {
                    s.toggle_takeover(false)
                })
                .id("proxy-sysproxy")
                .menu(i18n.menu_proxy)
                .checked(snapshot.sysproxy_enabled),
            );
        }
        if snapshot.can_control_tun {
            items.push(
                MenuItem::new(i18n.tray_tun, |s: &mut Client, _| s.toggle_takeover(true))
                    .id("proxy-tun")
                    .menu(i18n.menu_proxy)
                    .checked(snapshot.tun_enabled),
            );
        }
    }
    items.push(MenuItem::separator().menu(i18n.menu_proxy));
    items.push(with_shortcut(
        MenuItem::new(i18n.menu_proxy_refresh, |s: &mut Client, _| {
            s.refresh_snapshot()
        })
        .id("proxy-refresh")
        .menu(i18n.menu_proxy),
        "mod+r",
        true,
    ));
    items.push(
        MenuItem::new(i18n.settings_copy_shell_proxy, |s: &mut Client, tx| {
            let port = if s.config.mixed_port > 0 {
                s.config.mixed_port
            } else {
                s.preferences.managed_mixed_port
            };
            let snippet = rclash_backend::shell_proxy_export_snippet(
                "127.0.0.1",
                port,
                &s.preferences.sysproxy_bypass,
            );
            tx.copy_then(snippet, |s: &mut Client, res, tx| {
                if res.is_ok() {
                    let until = tx.clock() + 1.5;
                    s.shell_export_copied_until = Some(until);
                    tx.wake_at(until);
                }
            });
        })
        .id("proxy-copy-shell")
        .menu(i18n.menu_proxy),
    );

    // View menu
    items.push(with_shortcut(
        MenuItem::new(i18n.menu_view_command_palette, |s: &mut Client, _| {
            s.command_palette_open = !s.command_palette_open;
        })
        .id("view-palette")
        .menu(i18n.menu_view),
        "mod+k",
        true,
    ));
    items.push(with_shortcut(
        MenuItem::new(i18n.menu_view_toggle_sidebar, |s: &mut Client, _| {
            s.toggle_sidebar()
        })
        .id("view-sidebar")
        .menu(i18n.menu_view),
        "mod+b",
        true,
    ));
    items.push(MenuItem::separator().menu(i18n.menu_view));
    for (id, page, label) in [
        ("nav-home", NavPage::Home, i18n.nav_home),
        ("nav-proxies", NavPage::Proxies, i18n.nav_proxies),
        ("nav-profiles", NavPage::Profiles, i18n.nav_profiles),
        (
            "nav-connections",
            NavPage::Connections,
            i18n.nav_connections,
        ),
        ("nav-rules", NavPage::Rules, i18n.nav_rules),
        ("nav-logs", NavPage::Logs, i18n.nav_logs),
        ("nav-settings", NavPage::Settings, i18n.nav_settings),
    ] {
        items.push(
            MenuItem::with_action(label, move |s: &mut Client, tx: &mut Tx| {
                s.navigate(page);
                super::show_window(s, tx);
            })
            .id(id)
            .menu(i18n.menu_view),
        );
    }
    items.push(MenuItem::separator().menu(i18n.menu_view));
    items.push(with_shortcut(
        MenuItem::new(i18n.menu_view_zoom_in, |s: &mut Client, _| {
            s.adjust_zoom(0.1)
        })
        .id("view-zoom-in")
        .menu(i18n.menu_view),
        "mod+=",
        true,
    ));
    items.push(with_shortcut(
        MenuItem::new(i18n.menu_view_zoom_out, |s: &mut Client, _| {
            s.adjust_zoom(-0.1)
        })
        .id("view-zoom-out")
        .menu(i18n.menu_view),
        "mod+-",
        true,
    ));
    items.push(with_shortcut(
        MenuItem::new(i18n.menu_view_zoom_reset, |s: &mut Client, _| {
            s.set_zoom(1.0)
        })
        .id("view-zoom-reset")
        .menu(i18n.menu_view),
        "mod+0",
        true,
    ));

    // Window menu
    items.push(
        MenuItem::new(i18n.menu_app_open_window, super::show_window)
            .id("win-open")
            .menu(i18n.menu_window),
    );

    // Help menu
    items.push(
        MenuItem::new(i18n.menu_help_open_website, |s: &mut Client, tx: &mut Tx| {
            let _ = tx.open_url(rclash_backend::app_update::website_url(
                s.preferences.effective_locale(),
            ));
        })
        .id("help-website")
        .menu(i18n.menu_help),
    );
    items.push(
        MenuItem::new(i18n.menu_help_open_github, |_: &mut Client, tx: &mut Tx| {
            let _ = tx.open_url(rclash_backend::app_update::GITHUB_REPO);
        })
        .id("help-github")
        .menu(i18n.menu_help),
    );
    items.push(MenuItem::separator().menu(i18n.menu_help));
    items.push(
        MenuItem::new(i18n.menu_help_open_config_dir, |s: &mut Client, _| {
            open_path_in_file_manager(&s.profiles.paths().config_dir);
        })
        .id("help-config-dir")
        .menu(i18n.menu_help),
    );
    items.push(
        MenuItem::new(i18n.menu_help_open_data_dir, |s: &mut Client, _| {
            open_path_in_file_manager(&s.profiles.paths().data_dir);
        })
        .id("help-data-dir")
        .menu(i18n.menu_help),
    );

    // Dock menu (macOS)
    items.push(
        MenuItem::new(i18n.menu_app_open_window, super::show_window)
            .id("dock-open")
            .dock(),
    );
    if snapshot.can_change_mode {
        items.push(MenuItem::separator().dock());
        for (id, mode, label) in [
            ("dock-mode-rule", RoutingMode::Rule, i18n.mode_rule),
            ("dock-mode-global", RoutingMode::Global, i18n.mode_global),
            ("dock-mode-direct", RoutingMode::Direct, i18n.mode_direct),
        ] {
            items.push(
                MenuItem::with_action(label, move |s: &mut Client, _| s.change_mode(mode))
                    .id(id)
                    .dock()
                    .checked(snapshot.routing_mode == mode),
            );
        }
    }
    if snapshot.can_control_sysproxy || snapshot.can_control_tun {
        items.push(MenuItem::separator().dock());
        if snapshot.can_control_sysproxy {
            items.push(
                MenuItem::new(i18n.tray_system_proxy, |s: &mut Client, _| {
                    s.toggle_takeover(false)
                })
                .id("dock-sysproxy")
                .dock()
                .checked(snapshot.sysproxy_enabled),
            );
        }
        if snapshot.can_control_tun {
            items.push(
                MenuItem::new(i18n.tray_tun, |s: &mut Client, _| s.toggle_takeover(true))
                    .id("dock-tun")
                    .dock()
                    .checked(snapshot.tun_enabled),
            );
        }
    }

    items
}

pub(super) fn open_path_in_file_manager(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

#[test]
fn tooltip_changes_do_not_rebuild_selector_menus() {
    let initial = TraySnapshot::default();
    let mut next = TraySnapshot {
        mixed_port: 7890,
        active_outbound: Some("node".into()),
        is_reconnecting: true,
        ..initial.clone()
    };
    assert!(initial.same_menu(&next));
    next.selector_groups
        .push(("group".into(), "node".into(), Default::default()));
    assert!(!initial.same_menu(&next));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn tray_accent_changes_only_active_pixels_and_keeps_tun_badge() {
    let mut a = TraySnapshot {
        connected: true,
        accent: [240, 70, 50],
        ..Default::default()
    };
    let mut b = TraySnapshot {
        accent: [30, 150, 230],
        ..a.clone()
    };
    assert!(a.same_icon(&b));
    assert_eq!(a.icon(None), b.icon(None));
    a.sysproxy_enabled = true;
    b.sysproxy_enabled = true;
    let proxy = a.icon(None);
    for tun in [false, true] {
        a.tun_enabled = tun;
        b.tun_enabled = tun;
        assert!(!a.same_icon(&b));
        assert!(a.same_menu(&b));
        let first = a.icon(None);
        let second = b.icon(None);
        assert_ne!(first, second);
        if tun {
            assert_ne!(first, proxy);
        }
        for (left, right) in first.rgba.chunks_exact(4).zip(second.rgba.chunks_exact(4)) {
            assert_eq!(left[3], right[3]);
            if left[3] != 0 {
                assert_eq!(left[..3], a.accent);
                assert_eq!(right[..3], b.accent);
            }
        }
    }
}
