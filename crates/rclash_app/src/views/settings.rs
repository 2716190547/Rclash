use gpui::prelude::*;
use gpui::*;
use gpui_component::button::Button;
use gpui_component::input::{Editor, EditorState, Input, InputState};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::Sizable;
use rclash_backend::{resolve_core_binary_for_engine, CoreBinarySource};
use rclash_core::config::{
    CoreChannel, CoreEngine, Preferences, SupportedLocale, ThemeMode, CUSTOM_PALETTE_ID,
};
use rclash_core::formatting::format_bytes;
use rclash_core::hotkeys::HotkeyAction;
use rclash_core::i18n::I18nStrings;
use rclash_core::theme::PaletteSpec;
use std::sync::Arc;

use crate::platform;
use crate::state::{AppStore, AppUpdate, NavPage};
use crate::theme::{ThemeColors, TooltipColors};
use crate::tokens as tk;
use crate::views::components::{
    palette_preview_theme, render_help_text, render_icon_button, render_install_update_button,
    render_ios_toggle, render_loading_primary_button, render_loading_secondary_button,
    render_page_header, render_palette_card, render_primary_button, render_secondary_button,
    render_section, render_section_title, render_segment, render_segmented,
    render_setting_group_with_padding, render_setting_row, render_text_button, render_zoom_stepper,
};
use crate::views::{motion, svg_icon, ui_px, ui_rem, with_tooltip};

mod dns;

pub struct SettingsInputs {
    dns_editor: Entity<EditorState>,
    pub delay_url: Entity<InputState>,
    pub delay_timeout: Entity<InputState>,
    pub custom_core_path: Entity<InputState>,
    pub managed_port: Entity<InputState>,
    saved_port: u16,
    pub sysproxy_bypass: Entity<InputState>,
    pub custom_bg: Entity<InputState>,
    pub custom_surface: Entity<InputState>,
    pub custom_border: Entity<InputState>,
    pub custom_text: Entity<InputState>,
    pub custom_muted: Entity<InputState>,
    pub custom_accent: Entity<InputState>,
}

impl SettingsInputs {
    pub fn new(prefs: &Preferences, window: &mut Window, cx: &mut App) -> Self {
        let is_dark = matches!(prefs.theme_mode, ThemeMode::Dark);
        let variant = prefs.custom_theme.variant(is_dark);

        let make_input = |val: String, window: &mut Window, cx: &mut App| {
            cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                if !val.is_empty() {
                    state.set_value(val, window, cx);
                }
                state
            })
        };

        let dns_editor = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        let source = if prefs.dns.custom_yaml.is_empty() {
            rclash_backend::override_pipeline::dns::RULES_YAML.to_owned()
        } else {
            prefs.dns.custom_yaml.clone()
        };
        dns_editor.update(cx, |editor, cx| editor.set_value(source, window, cx));
        Self {
            dns_editor,
            delay_url: make_input(prefs.delay_test_url.clone(), window, cx),
            delay_timeout: make_input(prefs.delay_test_timeout_ms.to_string(), window, cx),
            custom_core_path: make_input(
                prefs
                    .custom_core_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                window,
                cx,
            ),
            managed_port: make_input(prefs.managed_mixed_port.to_string(), window, cx),
            saved_port: prefs.managed_mixed_port,
            sysproxy_bypass: make_input(prefs.sysproxy_bypass.join(", "), window, cx),
            custom_bg: make_input(variant.bg.clone().unwrap_or_default(), window, cx),
            custom_surface: make_input(variant.surface.clone().unwrap_or_default(), window, cx),
            custom_border: make_input(variant.border.clone().unwrap_or_default(), window, cx),
            custom_text: make_input(variant.text_primary.clone().unwrap_or_default(), window, cx),
            custom_muted: make_input(variant.text_muted.clone().unwrap_or_default(), window, cx),
            custom_accent: make_input(variant.accent.clone().unwrap_or_default(), window, cx),
        }
    }

    pub fn sync_port(&mut self, port: u16, window: &mut Window, cx: &mut App) {
        if self.saved_port != port {
            self.saved_port = port;
            self.managed_port.update(cx, |input, cx| {
                input.set_value(port.to_string(), window, cx);
            });
        }
    }
}

pub fn render_settings(
    store_entity: &Entity<AppStore>,
    inputs: &SettingsInputs,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let reduce_motion = store.preferences.reduce_motion;
    let wide_settings = layout.width >= 720.0;
    let core_ver_label = store
        .session
        .version
        .as_ref()
        .map(|v| v.version.clone())
        .unwrap_or_else(|| "—".to_string());
    let p = SettingsPage {
        store_entity,
        store,
        inputs,
        layout,
        theme,
        i18n,
        reduce_motion,
        tooltip_colors: theme.tooltip_colors(),
    };
    div()
        .p(ui_rem(layout.pad))
        .flex()
        .flex_col()
        .gap(ui_rem(layout.section_gap))
        .w_full()
        .child(render_page_header(i18n.nav_settings, None, theme))
        // Linux missing StatusNotifierWatcher notice
        .when(!store.tray_available, |el| {
            el.child(
                layout
                    .card(theme)
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.health_reconnecting)
                    .child(i18n.settings_linux_no_watcher_notice),
            )
        })
        .child(appearance_section(&p))
        .child(palette_section(&p))
        .child(delay_test_section(&p))
        .child(tray_section(&p))
        .child(hotkeys_section(&p, cx))
        .child(managed_core_section(&p))
        .child(dns::section(&p))
        .child(geodb_section(&p))
        .child(service_section(&p))
        .child(about_settings(
            store_entity,
            store,
            core_ver_label,
            wide_settings,
            layout,
            theme,
            i18n,
        ))
        .into_any_element()
}

/// Per-frame values shared by the settings sections.
#[derive(Clone, Copy)]
struct SettingsPage<'a> {
    store_entity: &'a Entity<AppStore>,
    store: &'a AppStore,
    inputs: &'a SettingsInputs,
    layout: super::PageLayout,
    theme: &'a ThemeColors,
    i18n: &'static I18nStrings,
    reduce_motion: bool,
    tooltip_colors: TooltipColors,
}

fn appearance_section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        layout,
        theme,
        i18n,
        reduce_motion,
        ..
    } = *p;
    let prefs = &store.preferences;
    let active_locale = prefs.effective_locale();
    let modes = [
        (
            ThemeMode::System,
            "theme-mode-system",
            i18n.settings_theme_system,
        ),
        (
            ThemeMode::Light,
            "theme-mode-light",
            i18n.settings_theme_light,
        ),
        (ThemeMode::Dark, "theme-mode-dark", i18n.settings_theme_dark),
    ];
    let mode_idx = modes
        .iter()
        .position(|(mode, ..)| *mode == prefs.theme_mode);
    let locale_store = store_entity.clone();
    let s_zoom = store_entity.clone();
    let on_set_zoom: Arc<dyn Fn(f32, &mut Window, &mut App)> = Arc::new(move |z, _w, cx| {
        s_zoom.update(cx, |s, cx| s.set_ui_zoom(z, cx));
    });
    render_setting_group_with_padding(
        Some(i18n.settings_appearance.into()),
        vec![
            render_setting_row(
                i18n.settings_theme_mode,
                None,
                render_segmented("seg-theme", mode_idx, modes.len(), reduce_motion, theme)
                    .w(ui_rem(tk::SETTINGS_THEME_W))
                    .max_w_full()
                    .children(modes.into_iter().map(|(mode, id, label)| {
                        let store = store_entity.clone();
                        let segment = render_segment(
                            id,
                            label,
                            prefs.theme_mode == mode,
                            theme,
                            move |_, _, cx| {
                                store.update(cx, |s, cx| s.set_theme_mode(mode, cx));
                            },
                        );
                        layout.fit_segment(segment, label, theme)
                    })),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_ui_zoom,
                None,
                render_zoom_stepper(prefs.clamped_zoom(), i18n, theme, on_set_zoom),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_reduce_motion,
                Some(i18n.settings_reduce_motion_desc.into()),
                render_ios_toggle(
                    "toggle-reduce-motion",
                    reduce_motion,
                    false,
                    reduce_motion,
                    theme,
                    {
                        let s_c = store_entity.clone();
                        let next = !reduce_motion;
                        move |_, _, cx| {
                            s_c.update(cx, |s, cx| s.set_reduce_motion(next, cx));
                        }
                    },
                ),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_language,
                None,
                Button::new("settings-language")
                    .small()
                    .w(ui_rem(tk::SETTINGS_LANGUAGE_W))
                    .h(ui_rem(tk::CONTROL_H))
                    .label(active_locale.native_name())
                    .dropdown_caret(true)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, _| {
                        let mut menu = menu
                            .min_w(ui_px(tk::SETTINGS_LANGUAGE_W, window))
                            .scrollable(true);
                        for locale in SupportedLocale::ALL {
                            let store = locale_store.clone();
                            menu = menu.item(
                                PopupMenuItem::new(locale.native_name())
                                    .checked(active_locale == locale)
                                    .on_click(move |_, _, cx| {
                                        store.update(cx, |s, cx| s.set_locale(locale, cx));
                                    }),
                            );
                        }
                        menu
                    }),
                theme,
            )
            .into_any_element(),
        ],
        theme,
        layout.card_px,
    )
}

fn palette_section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        inputs,
        layout,
        theme,
        i18n,
        reduce_motion,
        ..
    } = *p;
    let prefs = &store.preferences;
    let is_custom = prefs.palette == CUSTOM_PALETTE_ID;
    let store_custom_save = store_entity.clone();
    let store_custom_reset = store_entity.clone();
    let layout_w = layout.width;
    let palette_cols = if layout_w >= 920.0 {
        5
    } else if layout_w >= 680.0 {
        4
    } else if !layout.narrow {
        3
    } else {
        2
    };
    let c_bg = inputs.custom_bg.clone();
    let c_surf = inputs.custom_surface.clone();
    let c_brd = inputs.custom_border.clone();
    let c_txt = inputs.custom_text.clone();
    let c_mut = inputs.custom_muted.clone();
    let c_acc = inputs.custom_accent.clone();
    let theme_dark = theme.is_dark;
    let palette_cards = PaletteSpec::ALL_IDS
        .into_iter()
        .chain([CUSTOM_PALETTE_ID])
        .map(|pid| {
            let colors = palette_preview_theme(pid, theme.is_dark, &prefs.custom_theme);
            let store = store_entity.clone();
            render_palette_card(
                format!("palette-{pid}"),
                i18n.palette_name(pid),
                &colors,
                pid == CUSTOM_PALETTE_ID,
                prefs.palette == pid,
                theme,
                move |_, _, cx| {
                    store.update(cx, |s, cx| s.set_palette(pid.to_string(), cx));
                },
            )
        });
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(ui_rem(tk::TITLE_GAP))
                .child(render_section_title(i18n.settings_palette, theme))
                .child(
                    div()
                        .grid()
                        .grid_cols(palette_cols)
                        .gap(ui_rem(tk::GAP_COMPACT))
                        .children(palette_cards),
                ),
        )
        // Custom theme hex overrides (animated collapsible when Custom palette is selected)
        .child({
            let custom_section = if is_custom {
                Some(
                    render_section(
                        Some(i18n.settings_custom_theme.into()),
                        layout
                            .card(theme)
                            .flex()
                            .flex_col()
                            .gap(ui_rem(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(ui_rem(8.0))
                                    .child(render_secondary_button(
                                        "reset-custom-theme",
                                        i18n.settings_custom_reset,
                                        theme,
                                        move |_, _, cx| {
                                            store_custom_reset.update(cx, |s, cx| {
                                                s.reset_custom_theme(theme_dark, cx);
                                            });
                                        },
                                    ))
                                    .child(render_primary_button(
                                        "apply-custom-theme",
                                        i18n.settings_save,
                                        theme,
                                        move |_, _, cx| {
                                            let vals = [
                                                ("bg", c_bg.read(cx).value().to_string()),
                                                ("surface", c_surf.read(cx).value().to_string()),
                                                ("border", c_brd.read(cx).value().to_string()),
                                                (
                                                    "text_primary",
                                                    c_txt.read(cx).value().to_string(),
                                                ),
                                                ("text_muted", c_mut.read(cx).value().to_string()),
                                                ("accent", c_acc.read(cx).value().to_string()),
                                            ];
                                            store_custom_save.update(cx, |s, cx| {
                                                for (k, v) in vals {
                                                    s.set_custom_theme_field(theme_dark, k, &v, cx);
                                                }
                                            });
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .grid()
                                    .grid_cols(if layout_w >= 640.0 {
                                        3
                                    } else if layout_w >= 400.0 {
                                        2
                                    } else {
                                        1
                                    })
                                    .gap(ui_rem(8.0))
                                    .child(hex_field(
                                        theme,
                                        i18n.settings_custom_bg,
                                        &inputs.custom_bg,
                                    ))
                                    .child(hex_field(
                                        theme,
                                        i18n.settings_custom_surface,
                                        &inputs.custom_surface,
                                    ))
                                    .child(hex_field(
                                        theme,
                                        i18n.settings_custom_border,
                                        &inputs.custom_border,
                                    ))
                                    .child(hex_field(
                                        theme,
                                        i18n.settings_custom_text,
                                        &inputs.custom_text,
                                    ))
                                    .child(hex_field(
                                        theme,
                                        i18n.settings_custom_muted,
                                        &inputs.custom_muted,
                                    ))
                                    .child(hex_field(
                                        theme,
                                        i18n.settings_custom_accent,
                                        &inputs.custom_accent,
                                    )),
                            ),
                        theme,
                    )
                    .into_any_element(),
                )
            } else {
                None
            };
            motion::collapsible(
                "settings-custom-theme-collapse",
                custom_section.is_some(),
                layout.content_w,
                2.0 * layout.pad,
                reduce_motion,
                custom_section,
            )
            .gap_top(layout.section_gap)
        })
}

fn delay_test_section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        inputs,
        layout,
        theme,
        i18n,
        reduce_motion,
        ..
    } = *p;
    let delay_url_in = inputs.delay_url.clone();
    let delay_timeout_in = inputs.delay_timeout.clone();
    let store_delay = store_entity.clone();
    let store_manage_ep = store_entity.clone();
    let can_patch_runtime = store.session.capabilities.allow_runtime_config_patch;
    let allow_lan = store.core_config.allow_lan;
    let lan_ip_text = store.lan_ip.clone().unwrap_or_else(|| "—".to_string());
    let lan_copied = store.lan_ip_copied;
    let store_lan_copy = store_entity.clone();
    let store_lan_toggle = store_entity.clone();
    let ep_label = store
        .session
        .active_endpoint
        .as_ref()
        .map(|e| format!("{} ({})", e.short_label(), e.transport.transport_badge()))
        .unwrap_or_else(|| i18n.status_disconnected.to_string());
    render_setting_group_with_padding(
        Some(i18n.settings_delay_test.into()),
        vec![
            render_setting_row(
                i18n.settings_delay_url,
                None,
                div()
                    .w(ui_rem(320.0))
                    .max_w_full()
                    .child(Input::new(&inputs.delay_url)),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_delay_timeout,
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(ui_rem(8.0))
                    .child(
                        div()
                            .w(ui_rem(120.0))
                            .child(Input::new(&inputs.delay_timeout)),
                    )
                    .child(render_primary_button(
                        "save-delay-cfg",
                        i18n.settings_save,
                        theme,
                        move |_, _, cx| {
                            let url = delay_url_in.read(cx).value().to_string();
                            let timeout_ms = delay_timeout_in
                                .read(cx)
                                .value()
                                .trim()
                                .parse::<u32>()
                                .unwrap_or(5000);
                            store_delay.update(cx, |s, cx| {
                                s.set_delay_test_config(url, timeout_ms, cx);
                            });
                        },
                    )),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.home_lan_proxy,
                Some(
                    format!(
                        "{} ({}: {lan_ip_text})",
                        i18n.settings_lan_proxy_desc, i18n.home_lan_ip
                    )
                    .into(),
                ),
                div()
                    .flex()
                    .items_center()
                    .gap(ui_rem(8.0))
                    .child({
                        let btn = render_icon_button(
                            "settings-copy-lan-ip",
                            if lan_copied {
                                "icons/check.svg"
                            } else {
                                "icons/copy.svg"
                            },
                            if lan_copied {
                                i18n.home_copied
                            } else {
                                i18n.home_lan_ip
                            },
                            lan_copied,
                            theme,
                            move |_, _, cx| {
                                store_lan_copy.update(cx, |s, cx| s.copy_lan_ip(cx));
                            },
                        );
                        if lan_copied {
                            motion::fade_in_value(
                                div().child(btn),
                                "settings-lan-copied-anim",
                                reduce_motion,
                            )
                        } else {
                            btn.into_any_element()
                        }
                    })
                    .child(render_ios_toggle(
                        "settings-lan-toggle",
                        allow_lan,
                        !can_patch_runtime,
                        reduce_motion,
                        theme,
                        move |_, _, cx| {
                            store_lan_toggle.update(cx, |s, cx| s.toggle_allow_lan(cx));
                        },
                    )),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_endpoints_section,
                Some(ep_label.into()),
                render_secondary_button(
                    "settings-manage-endpoints",
                    i18n.settings_manage_endpoints,
                    theme,
                    move |_, _, cx| {
                        store_manage_ep.update(cx, |s, cx| {
                            s.set_nav_page(NavPage::Profiles, cx);
                        });
                    },
                ),
                theme,
            )
            .into_any_element(),
        ],
        theme,
        layout.card_px,
    )
}

fn tray_section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        layout,
        theme,
        i18n,
        reduce_motion,
        ..
    } = *p;
    let prefs = &store.preferences;
    render_setting_group_with_padding(
        Some(i18n.settings_tray_section.into()),
        vec![
            render_setting_row(
                i18n.settings_launch_at_login,
                Some(i18n.settings_launch_at_login_desc.into()),
                render_ios_toggle(
                    "toggle-launch-at-login",
                    prefs.launch_at_login,
                    false,
                    reduce_motion,
                    theme,
                    {
                        let s_c = store_entity.clone();
                        let next = !prefs.launch_at_login;
                        move |_, _, cx| {
                            s_c.update(cx, |s, cx| s.set_launch_at_login(next, cx));
                        }
                    },
                ),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_silent_start,
                Some(i18n.settings_silent_start_desc.into()),
                render_ios_toggle(
                    "toggle-silent-start",
                    prefs.silent_start,
                    false,
                    reduce_motion,
                    theme,
                    {
                        let s_c = store_entity.clone();
                        let next = !prefs.silent_start;
                        move |_, _, cx| {
                            s_c.update(cx, |s, cx| s.set_silent_start(next, cx));
                        }
                    },
                ),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_menubar_speed,
                None,
                render_ios_toggle(
                    "toggle-menubar-speed",
                    prefs.macos_menubar_speed,
                    false,
                    reduce_motion,
                    theme,
                    {
                        let s_c = store_entity.clone();
                        let next = !prefs.macos_menubar_speed;
                        move |_, _, cx| {
                            s_c.update(cx, |s, cx| s.set_macos_menubar_speed(next, cx));
                        }
                    },
                ),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_hide_dock_when_closed,
                None,
                render_ios_toggle(
                    "toggle-hide-dock",
                    prefs.macos_hide_dock_when_closed,
                    false,
                    reduce_motion,
                    theme,
                    {
                        let s_c = store_entity.clone();
                        let next = !prefs.macos_hide_dock_when_closed;
                        move |_, _, cx| {
                            s_c.update(cx, |s, cx| {
                                s.set_macos_hide_dock_when_closed(next, cx);
                            });
                        }
                    },
                ),
                theme,
            )
            .into_any_element(),
        ],
        theme,
        layout.card_px,
    )
}

fn localize_hotkey_action(action: HotkeyAction, i18n: &'static I18nStrings) -> &'static str {
    match action {
        HotkeyAction::TogglePanel => i18n.hotkey_toggle_panel,
        HotkeyAction::ToggleProxyPower => i18n.hotkey_toggle_proxy,
        HotkeyAction::ToggleSystemProxy => i18n.hotkey_toggle_sysproxy,
        HotkeyAction::ToggleTun => i18n.hotkey_toggle_tun,
        HotkeyAction::EnterLightweight => i18n.hotkey_enter_lightweight,
        HotkeyAction::ReactivateSubscription => i18n.hotkey_reactivate_subscription,
    }
}

fn hotkeys_section(p: &SettingsPage, cx: &App) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        layout,
        theme,
        i18n,
        reduce_motion,
        tooltip_colors,
        ..
    } = *p;
    let prefs = &store.preferences.hotkeys;
    let os = cx.platform_info().os;
    let pending = store.hotkey_pending;
    let recording = store.hotkey_recording;
    let conflict = store.hotkey_conflict.clone();
    let notice = store.hotkey_notice;
    let description = if pending {
        i18n.settings_hotkeys_updating.to_string()
    } else if let Some(err) = &store.hotkey_error {
        format!("{} {err}", i18n.settings_hotkeys_failed)
    } else {
        i18n.settings_hotkeys_desc.to_string()
    };

    let mut rows = vec![render_setting_row(
        i18n.settings_hotkeys_enable,
        Some(description.into()),
        div()
            .flex()
            .items_center()
            .gap(ui_rem(tk::GAP_COMPACT))
            .when(prefs.has_bindings(), |el| {
                let s_reset = store_entity.clone();
                el.child(render_secondary_button(
                    "hotkeys-reset-all",
                    i18n.settings_hotkeys_reset_all,
                    theme,
                    move |_, _, cx| {
                        s_reset.update(cx, |s, cx| s.reset_all_hotkeys(cx));
                    },
                ))
            })
            .child(render_ios_toggle(
                "toggle-global-hotkeys",
                prefs.enabled,
                pending,
                reduce_motion,
                theme,
                {
                    let s_tog = store_entity.clone();
                    let next = !prefs.enabled;
                    move |_, _, cx| {
                        s_tog.update(cx, |s, cx| s.set_hotkeys_enabled(next, cx));
                    }
                },
            )),
        theme,
    )
    .into_any_element()];

    for action in HotkeyAction::ALL {
        let is_recording = recording == Some(action);
        let raw_spec = prefs.binding(action);
        let has_binding = !raw_spec.trim().is_empty();
        let key_label = if is_recording {
            i18n.settings_hotkeys_recording.to_string()
        } else {
            crate::hotkeys::format_shortcut_spec(raw_spec, os)
                .unwrap_or_else(|| i18n.settings_hotkeys_unbound.to_string())
        };
        let row_conflict = conflict
            .as_ref()
            .filter(|(target, _, _)| *target == action)
            .cloned();
        let row_notice = notice
            .filter(|(target, _)| *target == action)
            .map(|(_, m)| m);

        let pill_bg = if is_recording || has_binding {
            theme.control_selection_bg()
        } else {
            theme.control_bg()
        };
        let pill_border = if is_recording {
            theme.accent
        } else {
            gpui::transparent_black()
        };
        let pill_text = if is_recording || has_binding {
            theme.selection_text()
        } else {
            theme.text_muted
        };
        let s_rec = store_entity.clone();
        let s_clr = store_entity.clone();
        let s_rep = store_entity.clone();
        let s_can = store_entity.clone();

        let control = div()
            .flex()
            .items_center()
            .gap(ui_rem(tk::TITLE_GAP))
            .child(with_tooltip(
                div()
                    .id(SharedString::from(format!("hotkey-btn-{}", action.id())))
                    .h(ui_rem(tk::CONTROL_H))
                    .min_w(ui_rem(116.0))
                    .px(ui_rem(tk::CONTROL_PX))
                    .rounded(ui_rem(tk::RADIUS))
                    .border_1()
                    .border_color(pill_border)
                    .bg(pill_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(ui_rem(tk::TITLE_GAP))
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .when(is_recording, |el| el.font_weight(FontWeight::MEDIUM))
                    .font_family(platform::DEFAULT_MONO_FONT)
                    .text_color(pill_text)
                    .when(!pending, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(theme.control_hover_bg()))
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                cx.stop_propagation();
                                s_rec.update(cx, |s, cx| {
                                    s.begin_recording_hotkey(action, window, cx);
                                });
                            })
                    })
                    .child(key_label),
                i18n.settings_hotkeys_edit_hint,
                None,
                tooltip_colors,
            ))
            .when(has_binding && !is_recording && !pending, |el| {
                el.child(render_text_button(
                    SharedString::from(format!("hotkey-clear-{}", action.id())),
                    i18n.settings_hotkeys_clear,
                    theme,
                    move |_, _, cx| {
                        cx.stop_propagation();
                        s_clr.update(cx, |s, cx| s.set_hotkey_binding(action, None, cx));
                    },
                ))
            });

        let row = div()
            .flex()
            .flex_col()
            .gap(ui_rem(tk::TITLE_GAP))
            .child(render_setting_row(
                localize_hotkey_action(action, i18n),
                None,
                control,
                theme,
            ))
            .when_some(row_notice, |el, msg| el.child(render_help_text(msg, theme)))
            .when_some(row_conflict, |el, (target, new_spec, conflicting)| {
                let conflict_name = localize_hotkey_action(conflicting, i18n);
                let key_display = crate::hotkeys::format_shortcut_spec(&new_spec, os)
                    .unwrap_or_else(|| new_spec.clone());
                let msg = format!(
                    "{} ({key_display})",
                    i18n.settings_hotkeys_conflict
                        .replace("{action}", conflict_name)
                );
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(ui_rem(tk::GAP_COMPACT))
                        .pb(ui_rem(tk::TITLE_GAP))
                        .child(render_help_text(msg, theme))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(ui_rem(tk::TITLE_GAP))
                                .child(render_text_button(
                                    SharedString::from(format!("hotkey-cancel-{}", target.id())),
                                    i18n.cancel,
                                    theme,
                                    move |_, _, cx| {
                                        s_can.update(cx, |s, cx| s.cancel_hotkey_conflict(cx));
                                    },
                                ))
                                .child(render_secondary_button(
                                    SharedString::from(format!("hotkey-replace-{}", target.id())),
                                    i18n.settings_hotkeys_replace,
                                    theme,
                                    move |_, _, cx| {
                                        s_rep.update(cx, |s, cx| {
                                            s.replace_hotkey_conflict(
                                                target,
                                                new_spec.clone(),
                                                conflicting,
                                                cx,
                                            );
                                        });
                                    },
                                )),
                        ),
                )
            });
        rows.push(row.into_any_element());
    }

    render_setting_group_with_padding(
        Some(i18n.settings_hotkeys_section.into()),
        rows,
        theme,
        layout.card_px,
    )
}

fn managed_core_section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        inputs,
        layout,
        theme,
        i18n,
        reduce_motion,
        tooltip_colors,
        ..
    } = *p;
    let prefs = &store.preferences;
    let (active_core_channel, selected_path) = store.selected_core_settings();
    let store_managed_toggle = store_entity.clone();
    let store_channel_save = store_entity.clone();
    let store_core_download = store_entity.clone();
    let store_bypass_save = store_entity.clone();
    let store_bypass_reset = store_entity.clone();
    let custom_core_in = inputs.custom_core_path.clone();
    let managed_port_in = inputs.managed_port.clone();
    let sysproxy_bypass_in = inputs.sysproxy_bypass.clone();
    let is_managed_running = store.session.capabilities.is_managed;
    let is_managed_stopping = store.managed_stopping;
    let is_managed_starting = store.managed_core_status.as_deref() == Some("Starting...");
    let core_download_busy = store.core_download_busy;
    let core_download_status = store.core_download_status.clone();
    let resolved_core = resolve_core_binary_for_engine(
        &store.paths,
        prefs.core_engine,
        active_core_channel,
        selected_path,
    );
    let core_source_desc = match &resolved_core {
        Some(r) => {
            let tag = match r.source {
                CoreBinarySource::Bundled => i18n.settings_core_source_bundled,
                CoreBinarySource::Downloaded(_) => i18n.settings_core_source_downloaded,
                CoreBinarySource::Custom => i18n.settings_core_source_custom,
                CoreBinarySource::EnvOverride => i18n.settings_core_source_env,
            };
            format!("{tag}: {}", r.path.display())
        }
        None => i18n.settings_core_source_missing.to_string(),
    };
    let engine_idx = match prefs.core_engine {
        CoreEngine::Mihomo => 0,
        CoreEngine::Meow => 1,
        CoreEngine::ClashRs => 2,
        CoreEngine::Concord => 3,
    };
    let channel_idx = match active_core_channel {
        CoreChannel::Stable => 0,
        CoreChannel::Alpha => 1,
        CoreChannel::Custom => 2,
    };
    render_setting_group_with_padding(
        Some(i18n.settings_managed_core.into()),
        vec![
            render_setting_row(
                i18n.settings_managed_core,
                None,
                if is_managed_running {
                    render_secondary_button(
                        "settings-managed-toggle",
                        i18n.settings_managed_stop,
                        theme,
                        move |_, _, cx| {
                            store_managed_toggle.update(cx, |s, cx| {
                                s.stop_managed_core(cx);
                            });
                        },
                    )
                    .into_any_element()
                } else {
                    render_loading_primary_button(
                        "settings-managed-toggle",
                        "icons/play.svg",
                        if is_managed_starting {
                            i18n.home_action_starting
                        } else {
                            i18n.settings_managed_start
                        },
                        is_managed_starting || is_managed_stopping,
                        reduce_motion,
                        theme,
                        move |_, _, cx| {
                            store_managed_toggle.update(cx, |s, cx| {
                                s.start_managed_core(cx);
                            });
                        },
                    )
                    .into_any_element()
                },
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_core_engine,
                None,
                render_segmented(
                    "seg-core-engine",
                    Some(engine_idx),
                    CoreEngine::ALL.len(),
                    reduce_motion,
                    theme,
                )
                .w(ui_rem(320.0))
                .max_w_full()
                .children(
                    [
                        (CoreEngine::Mihomo, i18n.settings_engine_mihomo),
                        (CoreEngine::Meow, i18n.settings_engine_meow),
                        (CoreEngine::ClashRs, i18n.settings_engine_clash_rs),
                        (CoreEngine::Concord, CoreEngine::Concord.display_name()),
                    ]
                    .into_iter()
                    .map(|(eng, label)| {
                        let active = prefs.core_engine == eng;
                        let s_c = store_entity.clone();
                        let segment = render_segment(
                            format!("core-engine-{}", eng as usize),
                            label,
                            active,
                            theme,
                            move |_, _, cx| {
                                s_c.update(cx, |s, cx| {
                                    s.set_core_engine(eng, cx);
                                });
                            },
                        );
                        layout.fit_segment(segment, label, theme)
                    }),
                ),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_core_channel,
                None,
                render_segmented(
                    "seg-core-channel",
                    Some(channel_idx),
                    3,
                    reduce_motion,
                    theme,
                )
                .w(ui_rem(240.0))
                .max_w_full()
                .children(
                    [
                        (CoreChannel::Stable, i18n.settings_channel_stable),
                        (CoreChannel::Alpha, i18n.settings_channel_alpha),
                        (CoreChannel::Custom, i18n.settings_channel_custom),
                    ]
                    .into_iter()
                    .map(|(ch, label)| {
                        let active = active_core_channel == ch;
                        let s_c = store_entity.clone();
                        let c_in = custom_core_in.clone();
                        let segment = render_segment(
                            format!("core-channel-{}", ch as usize),
                            label,
                            active,
                            theme,
                            move |_, _, cx| {
                                let custom = c_in.read(cx).value().to_string();
                                s_c.update(cx, |s, cx| {
                                    s.set_core_channel(ch, Some(custom), cx);
                                });
                            },
                        );
                        layout.fit_segment(segment, label, theme)
                    }),
                ),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_custom_core_path,
                None,
                div()
                    .w(ui_rem(320.0))
                    .max_w_full()
                    .child(Input::new(&inputs.custom_core_path)),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_managed_port,
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(ui_rem(8.0))
                    .child(
                        div()
                            .w(ui_rem(120.0))
                            .child(Input::new(&inputs.managed_port)),
                    )
                    .child(render_primary_button(
                        "save-managed-core-cfg",
                        i18n.settings_save,
                        theme,
                        move |_, _, cx| {
                            let custom = custom_core_in.read(cx).value().to_string();
                            let port = managed_port_in
                                .read(cx)
                                .value()
                                .trim()
                                .parse::<std::num::NonZeroU16>();
                            store_channel_save.update(cx, |s, cx| {
                                let Ok(port) = port else {
                                    s.last_error = Some(i18n.settings_invalid_port.into());
                                    cx.notify();
                                    return;
                                };
                                s.save_managed_core_settings(custom, port.get(), cx);
                            });
                        },
                    )),
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_core_source,
                Some(
                    if let Some(ver) = core_download_status {
                        format!("{core_source_desc} ({}: {ver})", i18n.settings_core_updated)
                    } else {
                        core_source_desc
                    }
                    .into(),
                ),
                if prefs.core_engine.supports_release_download()
                    && active_core_channel != CoreChannel::Custom
                {
                    with_tooltip(
                        render_loading_secondary_button(
                            "settings-download-core",
                            "icons/download.svg",
                            if core_download_busy {
                                i18n.settings_core_downloading
                            } else {
                                i18n.settings_core_download
                            },
                            core_download_busy,
                            reduce_motion,
                            theme,
                            move |_, _, cx| {
                                store_core_download.update(cx, |s, cx| s.download_core_binary(cx));
                            },
                        ),
                        i18n.settings_core_download_tip,
                        None,
                        tooltip_colors,
                    )
                    .into_any_element()
                } else {
                    div().into_any_element()
                },
                theme,
            )
            .into_any_element(),
            render_setting_row(
                i18n.settings_sysproxy_bypass,
                Some(i18n.settings_sysproxy_bypass_desc.into()),
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui_rem(8.0))
                    .child(
                        div()
                            .w(ui_rem(260.0))
                            .max_w_full()
                            .child(Input::new(&inputs.sysproxy_bypass)),
                    )
                    .child(render_secondary_button(
                        "reset-sysproxy-bypass",
                        i18n.settings_sysproxy_reset_default,
                        theme,
                        {
                            let bypass_in = sysproxy_bypass_in.clone();
                            move |_, window, cx| {
                                store_bypass_reset.update(cx, |s, cx| {
                                    s.reset_sysproxy_bypass(cx);
                                    let next_val = s.preferences.sysproxy_bypass.join(", ");
                                    bypass_in.update(cx, |st, cx| {
                                        st.set_value(next_val, window, cx);
                                    });
                                });
                            }
                        },
                    ))
                    .child(render_primary_button(
                        "save-sysproxy-bypass",
                        i18n.settings_save,
                        theme,
                        move |_, _, cx| {
                            let raw = sysproxy_bypass_in.read(cx).value().to_string();
                            store_bypass_save.update(cx, |s, cx| {
                                s.set_sysproxy_bypass(raw, cx);
                            });
                        },
                    )),
                theme,
            )
            .into_any_element(),
        ],
        theme,
        layout.card_px,
    )
}

fn geodb_section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        layout,
        theme,
        i18n,
        reduce_motion,
        tooltip_colors,
        ..
    } = *p;
    let store_geodb = store_entity.clone();
    let geodb_busy = store.geodb_busy;
    let layout_w = layout.width;
    let wide_settings = layout_w >= 720.0;
    let geodb_list = store.geodb_statuses.clone();
    render_section(
        Some(i18n.settings_geodb_section.into()),
        layout
            .card(theme)
            .flex()
            .flex_col()
            .gap(ui_rem(10.0))
            .child(
                div()
                    .grid()
                    .grid_cols(if wide_settings { 2 } else { 1 })
                    .gap(ui_rem(10.0))
                    .children(geodb_list.into_iter().map(|asset| {
                        let val = if asset.exists {
                            format_bytes(asset.size_bytes)
                        } else {
                            i18n.settings_geodb_missing.to_string()
                        };
                        div()
                            .px(ui_rem(10.0))
                            .py(ui_rem(7.0))
                            .rounded(ui_rem(tk::RADIUS))
                            .bg(theme.bg)
                            .border_1()
                            .border_color(theme.hairline())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(ui_rem(8.0))
                            .child(
                                div()
                                    .text_size(ui_rem(tk::TEXT_BODY))
                                    .text_color(theme.text_primary)
                                    .truncate()
                                    .child(asset.name),
                            )
                            .child(
                                div()
                                    .font_family(platform::DEFAULT_MONO_FONT)
                                    .text_size(ui_rem(tk::TEXT_SMALL))
                                    .text_color(if asset.exists {
                                        theme.text_muted
                                    } else {
                                        theme.health_reconnecting
                                    })
                                    .flex_shrink_0()
                                    .child(val),
                            )
                    })),
            )
            .child(div().flex().justify_end().child(with_tooltip(
                render_loading_secondary_button(
                    "settings-update-geodb",
                    "icons/refresh-cw.svg",
                    i18n.settings_geodb_update,
                    geodb_busy,
                    reduce_motion,
                    theme,
                    move |_, _, cx| {
                        store_geodb.update(cx, |s, cx| s.update_geodb(cx));
                    },
                ),
                i18n.settings_geodb_update_tip,
                None,
                tooltip_colors,
            ))),
        theme,
    )
}

fn service_section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        layout,
        theme,
        i18n,
        reduce_motion,
        tooltip_colors,
        ..
    } = *p;
    let store_svc_install = store_entity.clone();
    let store_svc_uninstall = store_entity.clone();
    let store_copy_export = store_entity.clone();
    let service_busy = store.service_busy;
    let service_active = store.service_running;
    let shell_hint = store.sysproxy_shell_export_hint.clone();
    render_section(
        Some(i18n.settings_service_section.into()),
        layout
            .card(theme)
            .flex()
            .flex_col()
            .gap(ui_rem(10.0))
            .child(render_setting_row(
                i18n.settings_service_section,
                Some(
                    if service_active {
                        i18n.settings_service_installed
                    } else {
                        i18n.settings_service_not_installed
                    }
                    .into(),
                ),
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui_rem(8.0))
                    .child(with_tooltip(
                        render_loading_primary_button(
                            "settings-install-service",
                            "icons/shield-check.svg",
                            if service_busy {
                                i18n.settings_service_installing
                            } else {
                                i18n.settings_service_install
                            },
                            service_busy,
                            reduce_motion,
                            theme,
                            move |_, _, cx| {
                                store_svc_install.update(cx, |s, cx| {
                                    s.install_rclash_service(cx);
                                });
                            },
                        ),
                        i18n.settings_service_install_tip,
                        None,
                        tooltip_colors,
                    ))
                    .child(with_tooltip(
                        render_loading_secondary_button(
                            "settings-uninstall-service",
                            "icons/trash.svg",
                            if service_busy {
                                i18n.settings_service_uninstalling
                            } else {
                                i18n.settings_service_uninstall
                            },
                            service_busy,
                            reduce_motion,
                            theme,
                            move |_, _, cx| {
                                store_svc_uninstall.update(cx, |s, cx| {
                                    s.uninstall_rclash_service(cx);
                                });
                            },
                        ),
                        i18n.settings_service_uninstall_tip,
                        None,
                        tooltip_colors,
                    )),
                theme,
            ))
            .when_some(shell_hint, |el, hint| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(ui_rem(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .text_size(ui_rem(tk::TEXT_SMALL))
                                .text_color(theme.text_muted)
                                .truncate()
                                .child(hint),
                        )
                        .child(with_tooltip(
                            render_secondary_button(
                                "copy-shell-export-btn",
                                i18n.settings_copy_shell_proxy,
                                theme,
                                move |_, _, cx| {
                                    store_copy_export
                                        .update(cx, |s, cx| s.copy_shell_proxy_export(cx));
                                },
                            ),
                            i18n.settings_copy_shell_tip,
                            None,
                            tooltip_colors,
                        )),
                )
            }),
        theme,
    )
}

fn hex_field(theme: &ThemeColors, label: &'static str, state: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(ui_rem(4.0))
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_SMALL))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(Input::new(state))
}

fn diag_row(theme: &ThemeColors, label: &'static str, value: String) -> Div {
    div()
        .min_w_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(ui_rem(12.0))
        .py(ui_rem(2.0))
        .child(
            div()
                .flex_shrink_0()
                .text_size(ui_rem(tk::TEXT_BODY))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(
            div()
                .min_w_0()
                .font_family(platform::DEFAULT_MONO_FONT)
                .text_size(ui_rem(tk::TEXT_SMALL))
                .text_color(theme.text_primary)
                .truncate()
                .child(value),
        )
}

fn about_settings(
    entity: &Entity<AppStore>,
    store: &AppStore,
    core_version: String,
    wide: bool,
    layout: super::PageLayout,
    theme: &ThemeColors,
    t: &'static I18nStrings,
) -> AnyElement {
    let configured = rclash_backend::app_update::configured();
    let reduce = store.preferences.reduce_motion;
    let status = match &store.app_update {
        AppUpdate::Current => Some(t.update_current.into()),
        AppUpdate::Ready(version, _) => Some(t.update_install_tip.replace("{}", version).into()),
        AppUpdate::Manual(version) => Some(format!("v{version}").into()),
        AppUpdate::Failed => Some(t.update_failed.into()),
        AppUpdate::RolledBack => Some(t.update_rollback.into()),
        _ => None,
    };
    let button = if let Some(version) = store.app_update.ready_version() {
        render_install_update_button(entity, version, false, theme, t)
    } else {
        let (label, busy) = match &store.app_update {
            AppUpdate::Checking { manual: true, .. } => (t.update_checking, true),
            AppUpdate::Installing => (t.update_installing, true),
            AppUpdate::Manual(_) => (t.update_download, false),
            _ if !configured => (t.update_download, false),
            _ => (t.update_check, false),
        };
        let action = entity.clone();
        let icon = if !configured || matches!(store.app_update, AppUpdate::Manual(_)) {
            "icons/download.svg"
        } else {
            "icons/refresh-cw.svg"
        };
        render_loading_secondary_button(
            "app-update-check",
            icon,
            label,
            busy,
            reduce,
            theme,
            move |_, _, cx| {
                if !busy {
                    action.update(cx, |s, cx| s.request_update_check(cx));
                }
            },
        )
        .when(busy, |el| el.cursor_default())
    };
    let mut rows = vec![render_setting_row(
        format!("{}  {}", t.settings_app_version, env!("CARGO_PKG_VERSION")),
        status,
        button,
        theme,
    )
    .into_any_element()];
    if matches!(store.app_update, AppUpdate::Failed) {
        let releases_url = if store.preferences.beta_updates {
            rclash_backend::app_update::RELEASES.to_string()
        } else {
            format!("{}/latest", rclash_backend::app_update::RELEASES)
        };
        rows.push(
            render_setting_row(
                "GitHub Releases",
                None,
                render_secondary_button(
                    "app-update-manual",
                    t.update_download,
                    theme,
                    move |_, _, cx| {
                        cx.open_url(&releases_url);
                    },
                ),
                theme,
            )
            .into_any_element(),
        );
    }
    if configured {
        let toggle = entity.clone();
        let enabled = store.preferences.beta_updates;
        rows.push(
            render_setting_row(
                t.update_beta_channel,
                None,
                render_ios_toggle(
                    "toggle-beta-updates",
                    enabled,
                    matches!(store.app_update, AppUpdate::Installing),
                    reduce,
                    theme,
                    move |_, _, cx| toggle.update(cx, |s, cx| s.set_beta_updates(!enabled, cx)),
                ),
                theme,
            )
            .into_any_element(),
        );
    }
    let website_url = rclash_backend::app_update::website_url(store.preferences.effective_locale());
    rows.push(
        render_setting_row(
            t.settings_website,
            Some("2716190547.github.io/Rclash".into()),
            render_secondary_button(
                "settings-open-website",
                t.menu_help_open_website,
                theme,
                move |_, _, cx| {
                    cx.open_url(website_url);
                },
            )
            .gap(ui_rem(6.0))
            .child(svg_icon("icons/arrow-up-right.svg", 13.5, theme.text_muted)),
            theme,
        )
        .into_any_element(),
    );
    rows.push(
        render_setting_row(
            "GitHub",
            Some("github.com/2716190547/Rclash".into()),
            render_secondary_button(
                "settings-open-github",
                t.menu_help_open_github,
                theme,
                |_, _, cx| {
                    cx.open_url(rclash_backend::app_update::GITHUB_REPO);
                },
            )
            .gap(ui_rem(6.0))
            .child(svg_icon("icons/arrow-up-right.svg", 13.5, theme.text_muted)),
            theme,
        )
        .into_any_element(),
    );
    rows.push(
        div()
            .grid()
            .grid_cols(if wide { 2 } else { 1 })
            .gap(ui_rem(tk::GAP_COMPACT))
            .py(ui_rem(tk::ROW_PY))
            .child(diag_row(theme, t.settings_core_version, core_version))
            .child(diag_row(
                theme,
                t.settings_config_dir,
                store.paths.config_dir.display().to_string(),
            ))
            .child(diag_row(
                theme,
                t.settings_data_dir,
                store.paths.data_dir.display().to_string(),
            ))
            .into_any_element(),
    );
    render_setting_group_with_padding(Some(t.settings_about.into()), rows, theme, layout.card_px)
        .into_any_element()
}
