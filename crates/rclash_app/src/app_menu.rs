use crate::actions::*;
use crate::platform;
use crate::state::{open_or_focus_main_window, AppStore, GlobalMainWindow, NavPage};
use gpui::{App, Entity, Global, Menu, MenuItem, OsAction, SystemMenuType};
use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use rclash_core::config::SupportedLocale;
use rclash_core::i18n::I18nStrings;
use rclash_core::models::RoutingMode;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMenuSnapshot {
    pub locale: SupportedLocale,
    pub connected: bool,
    pub is_managed: bool,
    pub routing_mode: RoutingMode,
    pub can_control_sysproxy: bool,
    pub sysproxy_enabled: bool,
    pub can_control_tun: bool,
    pub tun_enabled: bool,
}

pub struct GlobalAppMenuState(pub Mutex<Option<AppMenuSnapshot>>);

impl Global for GlobalAppMenuState {}

pub fn build_app_menus(snapshot: &AppMenuSnapshot) -> Vec<Menu> {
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

    let app_menu = Menu::new("Rclash").items([
        MenuItem::action(i18n.menu_app_open_window, OpenMainWindow),
        MenuItem::action(i18n.menu_app_settings, OpenSettings),
        MenuItem::action(i18n.update_check, CheckForUpdates),
        MenuItem::separator(),
        MenuItem::os_submenu(i18n.menu_app_services, SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action(i18n.menu_app_hide, HideApp),
        MenuItem::action(i18n.menu_app_hide_others, HideOthers),
        MenuItem::action(i18n.menu_app_show_all, ShowAll),
        MenuItem::separator(),
        MenuItem::action(i18n.menu_app_quit, QuitApp),
    ]);

    let mut proxy_items = vec![
        MenuItem::action(power_label, ToggleProxyPower),
        MenuItem::separator(),
        MenuItem::action(i18n.mode_rule, SetModeRule)
            .checked(snapshot.routing_mode == RoutingMode::Rule),
        MenuItem::action(i18n.mode_global, SetModeGlobal)
            .checked(snapshot.routing_mode == RoutingMode::Global),
        MenuItem::action(i18n.mode_direct, SetModeDirect)
            .checked(snapshot.routing_mode == RoutingMode::Direct),
    ];

    if snapshot.can_control_sysproxy || snapshot.can_control_tun {
        proxy_items.push(MenuItem::separator());
        if snapshot.can_control_sysproxy {
            proxy_items.push(
                MenuItem::action(i18n.tray_system_proxy, ToggleSystemProxy)
                    .checked(snapshot.sysproxy_enabled),
            );
        }
        if snapshot.can_control_tun {
            proxy_items.push(
                MenuItem::action(i18n.tray_tun, ToggleTun).checked(snapshot.tun_enabled),
            );
        }
    }

    proxy_items.extend([
        MenuItem::separator(),
        MenuItem::action(i18n.menu_proxy_refresh, RefreshProxies),
        MenuItem::action(i18n.settings_copy_shell_proxy, CopyShellProxy),
    ]);

    let proxy_menu = Menu::new(i18n.menu_proxy).items(proxy_items);

    let edit_menu = Menu::new(i18n.menu_edit).items([
        MenuItem::os_action(i18n.menu_edit_undo, Undo, OsAction::Undo),
        MenuItem::os_action(i18n.menu_edit_redo, Redo, OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action(i18n.menu_edit_cut, Cut, OsAction::Cut),
        MenuItem::os_action(i18n.menu_edit_copy, Copy, OsAction::Copy),
        MenuItem::os_action(i18n.menu_edit_paste, Paste, OsAction::Paste),
        MenuItem::os_action(i18n.menu_edit_select_all, SelectAll, OsAction::SelectAll),
    ]);

    let view_menu = Menu::new(i18n.menu_view).items([
        MenuItem::action(i18n.menu_view_command_palette, ToggleCommandPalette),
        MenuItem::action(i18n.menu_view_toggle_sidebar, ToggleSidebar),
        MenuItem::separator(),
        MenuItem::action(i18n.nav_home, NavigateHome),
        MenuItem::action(i18n.nav_proxies, NavigateProxies),
        MenuItem::action(i18n.nav_profiles, NavigateProfiles),
        MenuItem::action(i18n.nav_connections, NavigateConnections),
        MenuItem::action(i18n.nav_rules, NavigateRules),
        MenuItem::action(i18n.nav_logs, NavigateLogs),
        MenuItem::action(i18n.nav_settings, NavigateSettings),
        MenuItem::separator(),
        MenuItem::action(i18n.menu_view_zoom_in, ZoomIn),
        MenuItem::action(i18n.menu_view_zoom_out, ZoomOut),
        MenuItem::action(i18n.menu_view_zoom_reset, ZoomReset),
    ]);

    let window_menu = Menu::new(i18n.menu_window).items([
        MenuItem::action(i18n.menu_window_close, CloseWindow),
        MenuItem::action(i18n.menu_window_minimize, MinimizeWindow),
        MenuItem::action(i18n.menu_window_zoom, ZoomWindow),
        MenuItem::separator(),
        MenuItem::action(i18n.menu_app_open_window, OpenMainWindow),
    ]);

    let help_menu = Menu::new(i18n.menu_help).items([
        MenuItem::action(i18n.menu_help_open_website, OpenWebsite),
        MenuItem::action(i18n.menu_help_open_github, OpenGitHub),
        MenuItem::separator(),
        MenuItem::action(i18n.menu_help_open_config_dir, OpenConfigDir),
        MenuItem::action(i18n.menu_help_open_data_dir, OpenDataDir),
    ]);

    vec![
        app_menu,
        proxy_menu,
        edit_menu,
        view_menu,
        window_menu,
        help_menu,
    ]
}

pub fn build_dock_menu(snapshot: &AppMenuSnapshot) -> Vec<MenuItem> {
    let i18n = I18nStrings::for_locale(snapshot.locale);
    let mut items = vec![
        MenuItem::action(i18n.menu_app_open_window, OpenMainWindow),
        MenuItem::separator(),
        MenuItem::action(i18n.mode_rule, SetModeRule)
            .checked(snapshot.routing_mode == RoutingMode::Rule),
        MenuItem::action(i18n.mode_global, SetModeGlobal)
            .checked(snapshot.routing_mode == RoutingMode::Global),
        MenuItem::action(i18n.mode_direct, SetModeDirect)
            .checked(snapshot.routing_mode == RoutingMode::Direct),
    ];

    if snapshot.can_control_sysproxy || snapshot.can_control_tun {
        items.push(MenuItem::separator());
        if snapshot.can_control_sysproxy {
            items.push(
                MenuItem::action(i18n.tray_system_proxy, ToggleSystemProxy)
                    .checked(snapshot.sysproxy_enabled),
            );
        }
        if snapshot.can_control_tun {
            items.push(
                MenuItem::action(i18n.tray_tun, ToggleTun).checked(snapshot.tun_enabled),
            );
        }
    }

    items
}

pub fn sync_app_menus_if_changed(snapshot: AppMenuSnapshot, cx: &App) {
    let Some(state) = cx.try_global::<GlobalAppMenuState>() else {
        return;
    };
    {
        let Ok(mut guard) = state.0.lock() else {
            return;
        };
        if guard.as_ref() == Some(&snapshot) {
            return;
        }
        *guard = Some(snapshot.clone());
    }

    cx.set_menus(build_app_menus(&snapshot));
    cx.set_dock_menu(build_dock_menu(&snapshot));
}

pub fn register_global_menu_actions(store: Entity<AppStore>, cx: &mut App) {
    cx.on_action(|_: &OpenMainWindow, cx| {
        open_or_focus_main_window(cx);
    });

    {
        let s = store.clone();
        cx.on_action(move |_: &OpenSettings, cx| {
            s.update(cx, |st, cx| st.set_nav_page(NavPage::Settings, cx));
            open_or_focus_main_window(cx);
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &CheckForUpdates, cx| {
            s.update(cx, |st, cx| st.open_update_check(cx));
            open_or_focus_main_window(cx);
        });
    }

    macro_rules! register_nav {
        ($action:ty, $page:expr) => {{
            let s = store.clone();
            cx.on_action(move |_: &$action, cx| {
                s.update(cx, |st, cx| st.set_nav_page($page, cx));
                open_or_focus_main_window(cx);
            });
        }};
    }

    register_nav!(NavigateHome, NavPage::Home);
    register_nav!(NavigateProxies, NavPage::Proxies);
    register_nav!(NavigateProfiles, NavPage::Profiles);
    register_nav!(NavigateConnections, NavPage::Connections);
    register_nav!(NavigateRules, NavPage::Rules);
    register_nav!(NavigateLogs, NavPage::Logs);
    register_nav!(NavigateSettings, NavPage::Settings);

    {
        let s = store.clone();
        cx.on_action(move |_: &ToggleCommandPalette, cx| {
            let is_open = s.read(cx).window_open;
            if !is_open {
                s.update(cx, |st, cx| st.set_command_palette_open(true, cx));
                open_or_focus_main_window(cx);
            }
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &ToggleSidebar, cx| {
            s.update(cx, |st, cx| st.toggle_sidebar(cx));
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &ToggleProxyPower, cx| {
            s.update(cx, |st, cx| st.toggle_proxy_power(cx));
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &SetModeRule, cx| {
            s.update(cx, |st, cx| st.set_routing_mode(RoutingMode::Rule, cx));
        });
    }
    {
        let s = store.clone();
        cx.on_action(move |_: &SetModeGlobal, cx| {
            s.update(cx, |st, cx| st.set_routing_mode(RoutingMode::Global, cx));
        });
    }
    {
        let s = store.clone();
        cx.on_action(move |_: &SetModeDirect, cx| {
            s.update(cx, |st, cx| st.set_routing_mode(RoutingMode::Direct, cx));
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &ToggleSystemProxy, cx| {
            s.update(cx, |st, cx| st.toggle_system_proxy(cx));
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &ToggleTun, cx| {
            s.update(cx, |st, cx| st.toggle_tun(cx));
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &RefreshProxies, cx| {
            s.update(cx, |st, cx| {
                st.refresh_all_snapshot(cx);
                st.refresh_exit_ip(cx);
                st.probe_service_statuses(cx);
            });
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &CopyShellProxy, cx| {
            s.update(cx, |st, cx| st.copy_shell_proxy_export(cx));
        });
    }

    {
        let s = store.clone();
        cx.on_action(move |_: &ZoomIn, cx| {
            s.update(cx, |st, cx| {
                let next = (st.preferences.ui_zoom + 0.1).min(1.5);
                st.set_ui_zoom(next, cx);
            });
        });
    }
    {
        let s = store.clone();
        cx.on_action(move |_: &ZoomOut, cx| {
            s.update(cx, |st, cx| {
                let next = (st.preferences.ui_zoom - 0.1).max(0.8);
                st.set_ui_zoom(next, cx);
            });
        });
    }
    {
        let s = store.clone();
        cx.on_action(move |_: &ZoomReset, cx| {
            s.update(cx, |st, cx| st.set_ui_zoom(1.0, cx));
        });
    }

    cx.on_action(|_: &HideApp, cx| {
        cx.hide();
    });
    cx.on_action(|_: &HideOthers, cx| {
        cx.hide_other_apps();
    });
    cx.on_action(|_: &ShowAll, cx| {
        cx.unhide_other_apps();
    });

    cx.on_action(|_: &MinimizeWindow, cx| {
        if let Some(win) = cx
            .try_global::<GlobalMainWindow>()
            .and_then(|g| g.0.lock().ok().and_then(|l| *l))
        {
            let _ = win.update(cx, |_, window, _| {
                window.minimize_window();
            });
        }
    });
    cx.on_action(|_: &ZoomWindow, cx| {
        if let Some(win) = cx
            .try_global::<GlobalMainWindow>()
            .and_then(|g| g.0.lock().ok().and_then(|l| *l))
        {
            let _ = win.update(cx, |_, window, _| {
                window.zoom_window();
            });
        }
    });

    {
        let s = store.clone();
        cx.on_action(move |_: &OpenConfigDir, cx| {
            let dir = s.read(cx).paths.config_dir.clone();
            platform::open_path_in_file_manager(&dir);
        });
    }
    {
        let s = store.clone();
        cx.on_action(move |_: &OpenDataDir, cx| {
            let dir = s.read(cx).paths.data_dir.clone();
            platform::open_path_in_file_manager(&dir);
        });
    }
    {
        let s = store.clone();
        cx.on_action(move |_: &OpenWebsite, cx| {
            let locale = s.read(cx).preferences.effective_locale();
            cx.open_url(rclash_backend::app_update::website_url(locale));
        });
    }
    cx.on_action(|_: &OpenGitHub, cx| {
        cx.open_url(rclash_backend::app_update::GITHUB_REPO);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(locale: SupportedLocale, is_managed: bool, connected: bool) -> AppMenuSnapshot {
        AppMenuSnapshot {
            locale,
            connected,
            is_managed,
            routing_mode: RoutingMode::Global,
            can_control_sysproxy: is_managed,
            sysproxy_enabled: true,
            can_control_tun: is_managed,
            tun_enabled: false,
        }
    }

    #[test]
    fn builds_six_localized_top_level_menus() {
        let zh = build_app_menus(&sample_snapshot(SupportedLocale::ZhCn, true, true));
        assert_eq!(
            zh.iter().map(|m| m.name.as_ref()).collect::<Vec<_>>(),
            vec!["Rclash", "代理", "编辑", "视图", "窗口", "帮助"]
        );

        let en = build_app_menus(&sample_snapshot(SupportedLocale::En, true, true));
        assert_eq!(
            en.iter().map(|m| m.name.as_ref()).collect::<Vec<_>>(),
            vec!["Rclash", "Proxy", "Edit", "View", "Window", "Help"]
        );
    }

    #[test]
    fn proxy_menu_reflects_capabilities_checked_states_and_power_label() {
        let managed = build_app_menus(&sample_snapshot(SupportedLocale::ZhCn, true, true));
        let proxy_items = &managed[1].items;

        match &proxy_items[0] {
            MenuItem::Action { name, .. } => assert_eq!(name.as_ref(), "停止代理"),
            _ => panic!("expected power action"),
        }
        assert!(proxy_items
            .iter()
            .any(|it| matches!(it, MenuItem::Action { name, checked: true, .. } if name.as_ref() == "全局")));
        assert!(proxy_items
            .iter()
            .any(|it| matches!(it, MenuItem::Action { name, checked: true, .. } if name.as_ref() == "系统代理")));
        assert!(proxy_items
            .iter()
            .any(|it| matches!(it, MenuItem::Action { name, checked: false, .. } if name.as_ref() == "TUN 模式")));

        let external = build_app_menus(&sample_snapshot(SupportedLocale::En, false, false));
        let ext_items = &external[1].items;
        match &ext_items[0] {
            MenuItem::Action { name, .. } => assert_eq!(name.as_ref(), "Connect Core"),
            _ => panic!("expected connect action"),
        }
        assert!(!ext_items
            .iter()
            .any(|it| matches!(it, MenuItem::Action { name, .. } if name.as_ref() == "System Proxy" || name.as_ref() == "TUN Mode")));
    }

    #[test]
    fn dock_menu_respects_capabilities_and_mode() {
        let dock_managed = build_dock_menu(&sample_snapshot(SupportedLocale::En, true, true));
        assert!(dock_managed
            .iter()
            .any(|it| matches!(it, MenuItem::Action { name, checked: true, .. } if name.as_ref() == "Global")));
        assert!(dock_managed
            .iter()
            .any(|it| matches!(it, MenuItem::Action { name, checked: true, .. } if name.as_ref() == "System Proxy")));

        let dock_ext = build_dock_menu(&sample_snapshot(SupportedLocale::En, false, true));
        assert!(!dock_ext
            .iter()
            .any(|it| matches!(it, MenuItem::Action { name, .. } if name.as_ref() == "System Proxy" || name.as_ref() == "TUN Mode")));
    }
}
