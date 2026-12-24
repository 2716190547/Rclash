#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::*;
use rclash_app::actions::{CloseWindow, QuitApp};
use rclash_app::assets::AppAssets;
use rclash_app::platform;
use rclash_app::state::{
    handle_main_window_closed, open_or_focus_main_window, AppStore, GlobalAppStore,
    GlobalMainWindow, GlobalTray,
};
use rclash_app::theme;
use rclash_app::tokio_bridge::TokioBridge;
use rclash_app::tray::{TrayController, TrayEvent};
use rclash_core::config::{AppPaths, Preferences};
use std::sync::{Arc, Mutex};

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--update-helper")
    {
        if let Err(err) = rclash_app::updater::run_helper() {
            rclash_app::updater::log_event("helper", format!("fatal error: {err}"));
            eprintln!("Updater: {err}");
            std::process::exit(1);
        }
        return;
    }
    let portable_requested = std::env::args().any(|arg| arg == "--portable");
    let paths = AppPaths::resolve_with_portable(portable_requested);
    if std::env::args().any(|a| a == "--import-verge") {
        let Some(src) = rclash_backend::ClashVergeImporter::detect_source_dir() else {
            eprintln!("Clash Verge directory not found");
            std::process::exit(1);
        };
        let had_profiles = !rclash_backend::ProfileStore::new(paths.clone())
            .load_index()
            .profiles
            .is_empty();
        let report = match rclash_backend::ClashVergeImporter::import_from_dir(&src, &paths) {
            Ok(r) => r,
            Err(err) => {
                eprintln!("Import failed: {err}");
                std::process::exit(1);
            }
        };
        if report.imported_profiles.is_empty() {
            eprintln!(
                "No new profiles imported ({} skipped)",
                report.warnings.len()
            );
            return;
        }
        let mut prefs = Preferences::load_or_default(&paths.preferences_file());
        report.imported_settings.apply_to(&mut prefs, had_profiles);
        prefs.managed_mode_enabled = true;
        prefs.tun_enabled = true;
        prefs.sysproxy_enabled = true;
        if let Err(err) = prefs.save_atomic(&paths.preferences_file()) {
            eprintln!("Failed to save preferences: {err}");
            std::process::exit(1);
        }
        println!(
            "Imported {} profiles, {} overrides, {} GeoDB; active={:?}; mixed_port={}",
            report.imported_profiles.len(),
            report.imported_overrides.len(),
            report.imported_geodb.len(),
            report.active_profile_id,
            prefs.managed_mixed_port
        );
        return;
    }
    let resuming = std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--update-resume");
    let mut instance_guard = platform::acquire_single_instance_lock();
    if instance_guard.is_none() && resuming {
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            instance_guard = platform::acquire_single_instance_lock();
            if instance_guard.is_some() {
                break;
            }
        }
    }
    let Some(_instance_guard) = instance_guard else {
        if resuming {
            rclash_app::updater::log_event(
                "resume",
                "single-instance lock still held after 5000ms",
            );
        }
        return;
    };
    #[cfg(target_os = "windows")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--remove-autostart")
    {
        if let Err(err) = platform::set_launch_at_login(false) {
            eprintln!("{err}");
            std::process::exit(1);
        }
        return;
    }
    let _runtime_lock = match rclash_backend::desktop::lock_runtime(&paths) {
        Ok(lock) => lock,
        Err(err) => {
            eprintln!("{err}");
            return;
        }
    };
    let launched_via_autostart = std::env::args().any(|a| a == "--autostart");
    let (preferences, migrated) =
        Preferences::load_or_default_with_migrated(&paths.preferences_file());
    platform::sync_launch_at_login_if_enabled(preferences.launch_at_login);
    // A macOS LaunchAgent can also be installed outside the running app.
    // Reflect it in Settings so users can disable it with a single click.
    #[cfg(target_os = "macos")]
    let (preferences, migrated) =
        if !preferences.launch_at_login && platform::is_launch_at_login_enabled() {
            (
                Preferences {
                    launch_at_login: true,
                    ..preferences
                },
                true,
            )
        } else {
            (preferences, migrated)
        };
    if migrated {
        let _ = preferences.save_atomic(&paths.preferences_file());
    }
    let silent_start = preferences.silent_start;
    let hide_dock_when_closed = preferences.macos_hide_dock_when_closed;

    let tokio_bridge = TokioBridge::new().expect("failed to initialize TokioBridge");

    let app = gpui_platform::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::Explicit);

    app.on_reopen(|cx| {
        open_or_focus_main_window(cx);
    });

    app.run(move |cx: &mut App| {
        theme::init_components(cx);
        rclash_app::actions::bind_default_keys(cx);
        platform::install_screen_sleep_observer();

        cx.set_global(tokio_bridge);
        cx.set_global(GlobalMainWindow::default());

        let store_entity = cx.new(|_| AppStore::new(preferences, paths));
        cx.set_global(GlobalAppStore(store_entity.clone()));
        // Overlap the collision probe with tray/menu initialization at logon.
        // Update resume must still set its recovery flags before starting a core.
        let early_start =
            cfg!(target_os = "windows") && launched_via_autostart && silent_start && !resuming;
        let start_proxy = |store: &mut AppStore, cx: &mut Context<AppStore>| {
            store.run_startup_crash_recovery(cx);
            eprintln!(
                "[rclash startup] managed_mode_enabled={}, profiles={}, tun_enabled={}",
                store.preferences.managed_mode_enabled,
                store.profile_index.profiles.len(),
                store.preferences.tun_enabled
            );
            if store.preferences.managed_mode_enabled && !store.profile_index.profiles.is_empty() {
                store.start_managed_core(cx);
            } else {
                store.discover_and_connect(cx);
            }
        };
        if early_start {
            store_entity.update(cx, start_proxy);
        }
        cx.set_global(rclash_app::app_menu::GlobalAppMenuState(Mutex::new(None)));
        rclash_app::app_menu::register_global_menu_actions(store_entity.clone(), cx);
        rclash_app::app_menu::sync_app_menus_if_changed(
            store_entity.read(cx).app_menu_snapshot(),
            cx,
        );

        // Initialize cross-platform system tray inside app.run() (after NSApplication init on macOS).
        let (tray_tx, tray_rx) = async_channel::bounded::<TrayEvent>(32);
        let initial_snap = store_entity.read(cx).tray_snapshot();
        let tray = TrayController::init(tray_tx, initial_snap);
        let tray_ok = tray.tray_available();
        cx.set_global(GlobalTray(Arc::new(Mutex::new(tray))));

        let (hotkey_tx, hotkey_rx) =
            async_channel::bounded::<rclash_core::hotkeys::HotkeyAction>(32);
        let hotkey_host = rclash_app::hotkeys::HotkeyHost::new(hotkey_tx);
        cx.set_global(rclash_app::hotkeys::GlobalHotkeyHost(hotkey_host));
        let store_for_hotkeys = store_entity.clone();
        cx.spawn(async move |cx| {
            while let Ok(action) = hotkey_rx.recv().await {
                let _ = cx.update(|cx| {
                    rclash_app::hotkeys::dispatch_hotkey(action, &store_for_hotkeys, cx);
                });
            }
        })
        .detach();

        if !tray_ok {
            cx.set_quit_mode(QuitMode::LastWindowClosed);
        }
        store_entity.update(cx, |store, _| {
            store.tray_available = tray_ok;
        });

        // Reactive foreground tray event consumer (zero GPUI polling timers).
        let store_for_tray = store_entity.clone();
        cx.spawn(async move |cx| {
            while let Ok(ev) = tray_rx.recv().await {
                let _ = cx.update(|cx| match ev {
                    TrayEvent::ShowMainWindow => open_or_focus_main_window(cx),
                    TrayEvent::SetRoutingMode(mode) => {
                        store_for_tray.update(cx, |s, cx| s.set_routing_mode(mode, cx));
                    }
                    TrayEvent::ToggleSystemProxy => {
                        store_for_tray.update(cx, |s, cx| s.toggle_system_proxy(cx));
                    }
                    TrayEvent::ToggleTun => {
                        store_for_tray.update(cx, |s, cx| s.toggle_tun(cx));
                    }
                    TrayEvent::SelectProxy { group, node } => {
                        store_for_tray.update(cx, |s, cx| s.select_proxy(group, node, cx));
                    }
                    TrayEvent::QuitApp => {
                        store_for_tray.update(cx, |s, cx| s.shutdown_for_quit(cx));
                        cx.quit();
                    }
                });
            }
        })
        .detach();

        let store_for_quit = store_entity.clone();
        cx.on_action(move |_: &QuitApp, cx| {
            store_for_quit.update(cx, |s, cx| s.shutdown_for_quit(cx));
            cx.quit();
        });
        let store_for_os_quit = store_entity.clone();
        cx.on_app_quit(move |cx| {
            store_for_os_quit.update(cx, |s, cx| s.shutdown_for_quit(cx));
            async {}
        })
        .detach();
        cx.on_action(|_: &CloseWindow, cx| {
            if let Some(win) = cx
                .try_global::<GlobalMainWindow>()
                .and_then(|g| g.0.lock().ok().and_then(|l| *l))
            {
                let _ = win.update(cx, |_, window, _| {
                    window.remove_window();
                });
            }
            handle_main_window_closed(cx);
        });

        store_entity.update(cx, |store, cx| {
            store.start_app_updates(cx);
            store.start_subscription_updates(cx);
            store.sync_global_hotkeys(cx);
            store.refresh_geodb_statuses();
            store.refresh_service_status(cx);
            if !early_start {
                start_proxy(store, cx);
            }
        });

        if silent_start && tray_ok {
            if hide_dock_when_closed {
                platform::set_dock_policy(true);
            }
        } else {
            open_or_focus_main_window(cx);
        }
    });
}
