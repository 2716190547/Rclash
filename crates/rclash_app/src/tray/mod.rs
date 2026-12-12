use crate::assets::TrayIconMode;
use muda::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use rclash_core::config::SupportedLocale;
use rclash_core::i18n::I18nStrings;
use rclash_core::models::RoutingMode;
use rclash_core::BackendCapabilities;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
mod linux;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TraySnapshot {
    pub routing_mode: RoutingMode,
    pub capabilities: BackendCapabilities,
    pub connected: bool,
    pub is_reconnecting: bool,
    pub sysproxy_enabled: bool,
    pub tun_enabled: bool,
    pub mixed_port: u16,
    pub active_outbound: Option<String>,
    /// `(group_name, current_now, candidate_nodes)` capped to 8 Selector groups x 40 nodes.
    pub selector_groups: Vec<(String, String, Vec<String>)>,
    pub locale: SupportedLocale,
    pub menubar_speed_enabled: bool,
}

impl TraySnapshot {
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

/// Pure, cross-platform tray hover tooltip builder (kept within Windows 128-char szTip limit).
pub fn build_tray_tooltip(snapshot: &TraySnapshot) -> String {
    let i18n = I18nStrings::for_locale(snapshot.locale);
    let status = if snapshot.connected {
        i18n.home_running
    } else if snapshot.is_reconnecting {
        i18n.status_reconnecting
    } else {
        i18n.home_stopped
    };

    let takeover = if !snapshot.connected {
        i18n.tray_tip_off.to_string()
    } else if snapshot.tun_enabled && snapshot.sysproxy_enabled {
        if snapshot.mixed_port > 0 {
            format!("{} (:{} )", i18n.tray_tip_tun_and_sysproxy, snapshot.mixed_port)
                .replace(" )", ")")
        } else {
            i18n.tray_tip_tun_and_sysproxy.to_string()
        }
    } else if snapshot.tun_enabled {
        i18n.tray_tun.to_string()
    } else if snapshot.sysproxy_enabled {
        if snapshot.mixed_port > 0 {
            format!("{} (:{})", i18n.tray_system_proxy, snapshot.mixed_port)
        } else {
            i18n.tray_system_proxy.to_string()
        }
    } else {
        i18n.tray_tip_off.to_string()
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
                            outbound.to_string()
                        };
                        lines.push(format!("{prefix}{clipped}"));
                    }
                }
            }
        }
    }

    lines.join("\n")
}

#[derive(Debug, Clone)]
pub enum TrayCommand {
    UpdateMenu(TraySnapshot),
    UpdateIcon(TrayIconMode),
    UpdateTooltip(String),
    UpdateSpeedTitle(Option<String>),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    ShowMainWindow,
    SetRoutingMode(RoutingMode),
    ToggleSystemProxy,
    ToggleTun,
    SelectProxy { group: String, node: String },
    QuitApp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayMenuSpec {
    Action {
        label: String,
        checked: Option<bool>,
        event: TrayEvent,
    },
    Submenu {
        label: String,
        items: Vec<TrayMenuSpec>,
    },
    Separator,
}

/// Pure, thread-safe menu specification builder for unit testing and `muda::Menu` construction.
pub fn build_menu_spec(snapshot: &TraySnapshot) -> Vec<TrayMenuSpec> {
    let i18n = I18nStrings::for_locale(snapshot.locale);
    let mut out = Vec::new();

    out.push(TrayMenuSpec::Action {
        label: i18n.tray_open_window.to_string(),
        checked: None,
        event: TrayEvent::ShowMainWindow,
    });
    out.push(TrayMenuSpec::Separator);

    let mode_items = [
        (RoutingMode::Rule, i18n.mode_rule),
        (RoutingMode::Global, i18n.mode_global),
        (RoutingMode::Direct, i18n.mode_direct),
    ]
    .into_iter()
    .map(|(mode, label)| TrayMenuSpec::Action {
        label: label.to_string(),
        checked: Some(snapshot.routing_mode == mode),
        event: TrayEvent::SetRoutingMode(mode),
    })
    .collect();
    out.push(TrayMenuSpec::Submenu {
        label: i18n.tray_routing_mode.to_string(),
        items: mode_items,
    });

    // Phase 1 external mode never renders System Proxy / TUN toggles in tray.
    if snapshot.capabilities.can_control_sysproxy {
        out.push(TrayMenuSpec::Action {
            label: i18n.tray_system_proxy.to_string(),
            checked: Some(snapshot.sysproxy_enabled),
            event: TrayEvent::ToggleSystemProxy,
        });
    }
    if snapshot.capabilities.can_control_tun {
        out.push(TrayMenuSpec::Action {
            label: i18n.tray_tun.to_string(),
            checked: Some(snapshot.tun_enabled),
            event: TrayEvent::ToggleTun,
        });
    }

    if !snapshot.selector_groups.is_empty() {
        out.push(TrayMenuSpec::Separator);
        for (group, now, nodes) in snapshot.selector_groups.iter().take(8) {
            let items = nodes
                .iter()
                .take(40)
                .map(|node| TrayMenuSpec::Action {
                    label: node.clone(),
                    checked: Some(node == now),
                    event: TrayEvent::SelectProxy {
                        group: group.clone(),
                        node: node.clone(),
                    },
                })
                .collect();
            out.push(TrayMenuSpec::Submenu {
                label: group.clone(),
                items,
            });
        }
    }

    out.push(TrayMenuSpec::Separator);
    out.push(TrayMenuSpec::Action {
        label: i18n.tray_quit.to_string(),
        checked: None,
        event: TrayEvent::QuitApp,
    });
    out
}

pub fn build_menu_from_snapshot(
    snapshot: &TraySnapshot,
) -> Result<(Menu, HashMap<MenuId, TrayEvent>), String> {
    let menu = Menu::new();
    let mut map = HashMap::new();

    fn append_spec(
        spec: TrayMenuSpec,
        add_item: &mut dyn FnMut(&dyn muda::IsMenuItem) -> Result<(), String>,
        map: &mut HashMap<MenuId, TrayEvent>,
    ) -> Result<(), String> {
        match spec {
            TrayMenuSpec::Separator => {
                add_item(&PredefinedMenuItem::separator())?;
            }
            TrayMenuSpec::Action {
                label,
                checked: None,
                event,
            } => {
                let item = MenuItem::new(label, true, None);
                map.insert(item.id().clone(), event);
                add_item(&item)?;
            }
            TrayMenuSpec::Action {
                label,
                checked: Some(is_checked),
                event,
            } => {
                let item = CheckMenuItem::new(label, true, is_checked, None);
                map.insert(item.id().clone(), event);
                add_item(&item)?;
            }
            TrayMenuSpec::Submenu { label, items } => {
                let sub = Submenu::new(label, true);
                for child in items {
                    append_spec(
                        child,
                        &mut |item| sub.append(item).map_err(|e| e.to_string()),
                        map,
                    )?;
                }
                add_item(&sub)?;
            }
        }
        Ok(())
    }

    for entry in build_menu_spec(snapshot) {
        append_spec(
            entry,
            &mut |item| menu.append(item).map_err(|e| e.to_string()),
            &mut map,
        )?;
    }

    Ok((menu, map))
}

pub struct TrayController {
    #[cfg(target_os = "macos")]
    inner: Option<macos::MacosTray>,
    #[cfg(target_os = "windows")]
    inner: Option<windows::WindowsTray>,
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    inner: Option<linux::LinuxTray>,
    last_snapshot: Option<TraySnapshot>,
    last_icon_mode: TrayIconMode,
    last_tooltip: String,
    last_menu_rebuild: Instant,
    last_speed_title: Option<String>,
}

impl TrayController {
    pub fn init(event_tx: async_channel::Sender<TrayEvent>, initial: TraySnapshot) -> Self {
        let initial_icon_mode = initial.icon_mode();
        let initial_tooltip = build_tray_tooltip(&initial);
        #[cfg(target_os = "macos")]
        let inner = macos::MacosTray::new(event_tx, &initial).ok();
        #[cfg(target_os = "windows")]
        let inner = windows::WindowsTray::new(event_tx, initial.clone()).ok();
        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        let inner = linux::LinuxTray::new(event_tx, initial.clone()).ok();

        Self {
            inner,
            last_snapshot: Some(initial),
            last_icon_mode: initial_icon_mode,
            last_tooltip: initial_tooltip,
            last_menu_rebuild: Instant::now(),
            last_speed_title: None,
        }
    }

    pub fn tray_available(&self) -> bool {
        self.inner.is_some()
    }

    pub fn update_menu_if_changed(&mut self, snapshot: TraySnapshot) {
        let next_icon_mode = snapshot.icon_mode();
        if next_icon_mode != self.last_icon_mode {
            self.last_icon_mode = next_icon_mode;
            if let Some(inner) = self.inner.as_mut() {
                inner.update_icon(next_icon_mode);
            }
        }

        let next_tooltip = build_tray_tooltip(&snapshot);
        if next_tooltip != self.last_tooltip {
            self.last_tooltip = next_tooltip.clone();
            if let Some(inner) = self.inner.as_mut() {
                inner.update_tooltip(next_tooltip);
            }
        }

        if self.last_snapshot.as_ref() == Some(&snapshot) {
            return;
        }
        // Debounce menu rebuilds to at most once every 250ms unless key mode/takeover state changed.
        let immediate_change = self.last_snapshot.as_ref().is_some_and(|prev| {
            prev.routing_mode != snapshot.routing_mode
                || prev.connected != snapshot.connected
                || prev.sysproxy_enabled != snapshot.sysproxy_enabled
                || prev.tun_enabled != snapshot.tun_enabled
                || prev.locale != snapshot.locale
        });
        if !immediate_change && self.last_menu_rebuild.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_snapshot = Some(snapshot.clone());
        self.last_menu_rebuild = Instant::now();
        if let Some(inner) = self.inner.as_mut() {
            inner.update_menu(snapshot);
        }
    }

    pub fn update_speed_title(&mut self, title: Option<String>) {
        if crate::platform::is_screen_asleep() {
            return;
        }
        if self.last_speed_title == title {
            return;
        }
        self.last_speed_title = title.clone();
        if let Some(inner) = self.inner.as_mut() {
            inner.update_speed_title(title);
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(mut inner) = self.inner.take() {
            inner.shutdown();
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_mode_distinguishes_off_sysproxy_and_tun() {
        let off = TraySnapshot {
            connected: false,
            sysproxy_enabled: true,
            tun_enabled: true,
            ..Default::default()
        };
        assert_eq!(off.icon_mode(), TrayIconMode::Off);

        let idle = TraySnapshot {
            connected: true,
            sysproxy_enabled: false,
            tun_enabled: false,
            ..Default::default()
        };
        assert_eq!(idle.icon_mode(), TrayIconMode::Off);

        let sysproxy = TraySnapshot {
            connected: true,
            sysproxy_enabled: true,
            tun_enabled: false,
            ..Default::default()
        };
        assert_eq!(sysproxy.icon_mode(), TrayIconMode::SystemProxy);

        let tun = TraySnapshot {
            connected: true,
            sysproxy_enabled: true,
            tun_enabled: true,
            ..Default::default()
        };
        assert_eq!(tun.icon_mode(), TrayIconMode::Tun);
    }

    #[test]
    fn tray_tooltip_contains_essential_info_and_fits_windows_limit() {
        let zh_tun = TraySnapshot {
            routing_mode: RoutingMode::Rule,
            connected: true,
            sysproxy_enabled: true,
            tun_enabled: true,
            mixed_port: 7890,
            active_outbound: Some("Proxy → 🇭🇰 香港节点-极长名称测试-012345678901234567890123456789012345678901234567890123456789".into()),
            locale: SupportedLocale::ZhCn,
            ..Default::default()
        };
        let tip = build_tray_tooltip(&zh_tun);
        assert!(tip.contains("运行中"));
        assert!(tip.contains("TUN + 系统代理 (:7890)"));
        assert!(tip.contains("规则"));
        assert!(tip.contains("节点: "));
        assert!(tip.chars().count() <= 120);

        let en_off = TraySnapshot {
            connected: false,
            locale: SupportedLocale::En,
            ..Default::default()
        };
        let off_tip = build_tray_tooltip(&en_off);
        assert!(off_tip.contains("Stopped"));
        assert!(off_tip.contains("Off"));
    }
}
