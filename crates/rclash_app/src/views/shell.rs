use gpui::prelude::*;
use gpui::*;
use gpui_component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::table::{TableEvent, TableState};
use rclash_backend::CollisionKind;
use rclash_core::formatting::format_speed_fixed;
use rclash_core::i18n::I18nStrings;
use rclash_core::models::{CoreEndpoint, EndpointHealth, RoutingMode};

use crate::actions::*;
use crate::platform;
use crate::state::{AppStore, NavPage};
use crate::theme::{sync_component_theme, ThemeColors};
use crate::tokens as tk;
use crate::views::{
    card,
    components::{
        render_brand_symbol, render_destructive_button, render_icon_button,
        render_icon_button_sized, render_primary_button, render_secondary_button,
    },
    connections::{render_connections, ConnectionsTableDelegate},
    home::render_home,
    logs::render_logs,
    motion::{self, FolderSpring},
    profiles::{render_profiles, ProfilesInputs},
    proxies::render_proxies,
    rules::render_rules,
    settings::{render_settings, SettingsInputs},
    slide_thumb::{SlideThumb, SlotLayout},
    svg_icon, ui_px, ui_rem, with_tooltip, TooltipView,
};

#[derive(Clone)]
enum PaletteDispatch {
    Navigate(NavPage),
    Mode(RoutingMode),
    SelectProxy { group: String, node: String },
    ConnectEndpoint(CoreEndpoint),
    RefreshProxies,
    ToggleSidebar,
}

pub struct ShellView {
    pub store: Entity<AppStore>,
    pub focus_handle: FocusHandle,
    pub proxy_search: Entity<InputState>,
    pub connections_search: Entity<InputState>,
    pub rules_search: Entity<InputState>,
    pub logs_search: Entity<InputState>,
    pub connections_table: Entity<TableState<ConnectionsTableDelegate>>,
    pub profiles_inputs: ProfilesInputs,
    pub settings_inputs: SettingsInputs,
    pub command_state: Entity<CommandState>,
    pub sidebar_spring: FolderSpring,
    pub sidebar_logo_hovered: bool,
    pub sidebar_logo_spring: FolderSpring,
    pub sidebar_resizing: bool,
    pub sidebar_drag_width: Option<f32>,
    pub sidebar_handle_hovered: bool,
    _subscriptions: Vec<Subscription>,
}

impl ShellView {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(target_os = "macos")]
        window.on_next_frame(|window, _| platform::compact_traffic_lights(window));
        let focus_handle = cx.focus_handle();
        let (theme, i18n, prefs_snapshot, initial_collapsed) = {
            let s = store.read(cx);
            let theme = ThemeColors::from_preferences(&s.preferences, false);
            let i18n = I18nStrings::for_locale(s.preferences.effective_locale());
            (theme, i18n, s.preferences.clone(), s.sidebar_collapsed)
        };
        let mut sidebar_spring = FolderSpring::default();
        sidebar_spring.seed_position(
            if initial_collapsed { 0.0 } else { 1.0 },
            cx.background_executor().now(),
        );
        let mut sidebar_logo_spring = FolderSpring::default();
        sidebar_logo_spring.seed_position(0.0, cx.background_executor().now());
        let settings_inputs = SettingsInputs::new(&prefs_snapshot, window, cx);
        let proxy_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.proxies_search_placeholder));
        let connections_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n.connections_search_placeholder)
        });
        let rules_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.rules_search_placeholder));
        let logs_search =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.logs_search_placeholder));
        let connections_table = cx.new(|cx| {
            let delegate = ConnectionsTableDelegate::new(store.clone(), theme, i18n);
            TableState::new(delegate, window, cx)
                .sortable(true)
                .multi_sort(true)
                .row_selectable(true)
        });
        let profiles_inputs = ProfilesInputs::new(i18n, window, cx);
        let command_state = cx.new(|cx| CommandState::new(window, cx));

        let sub = cx.observe(&store, |_this, _store, cx| {
            cx.notify();
        });
        let search_sub = cx.observe(&proxy_search, |_this, _in, cx| {
            cx.notify();
        });
        let conn_search_sub = cx.subscribe(&connections_search, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let q = state.read(cx).value().to_string();
                this.store.update(cx, |s, cx| s.set_connections_search(q, cx));
            }
        });
        let rules_search_sub = cx.subscribe(&rules_search, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let q = state.read(cx).value().to_string();
                this.store.update(cx, |s, cx| s.set_rules_search(q, cx));
            }
        });
        let logs_search_sub = cx.subscribe(&logs_search, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let q = state.read(cx).value().to_string();
                this.store.update(cx, |s, cx| s.set_log_search(q, cx));
            }
        });
        let table_sub = cx.subscribe(&connections_table, |this, state, event: &TableEvent, cx| {
            if let TableEvent::SelectRow(row_ix) = event {
                let id = state
                    .read(cx)
                    .delegate()
                    .rows
                    .get(*row_ix)
                    .map(|r| r.record.id.clone());
                this.store.update(cx, |s, cx| s.select_connection(id, cx));
            }
        });

        Self {
            store,
            focus_handle,
            proxy_search,
            connections_search,
            rules_search,
            logs_search,
            connections_table,
            profiles_inputs,
            settings_inputs,
            command_state,
            sidebar_spring,
            sidebar_logo_hovered: false,
            sidebar_logo_spring,
            sidebar_resizing: false,
            sidebar_drag_width: None,
            sidebar_handle_hovered: false,
            _subscriptions: vec![
                sub,
                search_sub,
                conn_search_sub,
                rules_search_sub,
                logs_search_sub,
                table_sub,
                #[cfg(target_os = "macos")]
                cx.observe_window_bounds(window, |_, window, _| {
                    window.on_next_frame(|window, _| platform::compact_traffic_lights(window));
                }),
            ],
        }
    }

    fn finish_sidebar_resize(&mut self, cx: &mut Context<Self>) {
        if !self.sidebar_resizing {
            return;
        }
        self.sidebar_resizing = false;
        let Some(drag_w) = self.sidebar_drag_width.take() else {
            cx.notify();
            return;
        };
        let collapsed_w = if cfg!(target_os = "macos") {
            tk::SIDEBAR_COLLAPSED_W_MACOS
        } else {
            tk::SIDEBAR_COLLAPSED_W
        };
        let now = cx.background_executor().now();
        if drag_w < 124.0 {
            let expanded_w = self.store.read(cx).preferences.clamped_sidebar_width();
            let frac = ((drag_w - collapsed_w) / (expanded_w - collapsed_w).max(1.0)).clamp(0.0, 1.0);
            self.sidebar_spring.seed_position(frac, now);
            self.sidebar_logo_hovered = false;
            self.store.update(cx, |s, cx| s.set_sidebar_collapsed(true, cx));
        } else {
            let final_w = drag_w.clamp(tk::SIDEBAR_MIN_EXPANDED_W, tk::SIDEBAR_MAX_W);
            let frac = ((drag_w - collapsed_w) / (final_w - collapsed_w).max(1.0)).clamp(0.0, 1.0);
            self.sidebar_spring.seed_position(frac, now);
            self.store.update(cx, |s, cx| {
                s.set_sidebar_width(final_w, cx);
                s.set_sidebar_collapsed(false, cx);
            });
        }
        cx.notify();
    }

    fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = !self.store.read(cx).command_palette_open;
        self.store.update(cx, |s, cx| {
            s.set_command_palette_open(next, cx);
        });
        if next {
            self.command_state.update(cx, |cs, cx| {
                cs.set_query("", window, cx);
                cs.focus(window, cx);
            });
        }
    }

    fn nav_items(i18n: &'static I18nStrings) -> [(NavPage, &'static str, &'static str); 7] {
        [
            (NavPage::Home, i18n.nav_home, "icons/house.svg"),
            (NavPage::Proxies, i18n.nav_proxies, "icons/globe.svg"),
            (NavPage::Profiles, i18n.nav_profiles, "icons/layers.svg"),
            (
                NavPage::Connections,
                i18n.nav_connections,
                "icons/activity.svg",
            ),
            (NavPage::Rules, i18n.nav_rules, "icons/list-filter.svg"),
            (NavPage::Logs, i18n.nav_logs, "icons/terminal.svg"),
            (NavPage::Settings, i18n.nav_settings, "icons/settings.svg"),
        ]
    }

    fn render_command_palette(
        &self,
        viewport_w: f32,
        theme: &ThemeColors,
        i18n: &'static I18nStrings,
        cx: &App,
    ) -> AnyElement {
        let store = self.store.read(cx);
        let mut groups: Vec<CommandGroup> = Vec::new();
        let mut dispatches: Vec<Vec<PaletteDispatch>> = Vec::new();

        // 1. Navigation
        let mut nav_group = CommandGroup::new().label(i18n.command_group_navigation);
        let mut nav_disp = Vec::new();
        for (page, label, _) in Self::nav_items(i18n) {
            nav_group = nav_group.item(
                CommandItem::new()
                    .label(label)
                    .checked(store.nav_page == page),
            );
            nav_disp.push(PaletteDispatch::Navigate(page));
        }
        groups.push(nav_group);
        dispatches.push(nav_disp);

        // 2. Routing Mode
        let mut mode_group = CommandGroup::new().label(i18n.command_group_routing_mode);
        let mut mode_disp = Vec::new();
        for (mode, label) in [
            (RoutingMode::Rule, i18n.mode_rule),
            (RoutingMode::Global, i18n.mode_global),
            (RoutingMode::Direct, i18n.mode_direct),
        ] {
            mode_group = mode_group.item(
                CommandItem::new()
                    .label(format!("{}: {label}", i18n.home_routing_mode))
                    .checked(store.core_config.mode == mode),
            );
            mode_disp.push(PaletteDispatch::Mode(mode));
        }
        groups.push(mode_group);
        dispatches.push(mode_disp);

        // 3. Quick Proxy Switch (first 3 Selector groups, up to 15 nodes each)
        let mut proxy_items = Vec::new();
        let mut proxy_disp = Vec::new();
        for g in store
            .proxies
            .groups
            .iter()
            .filter(|g| !g.hidden && g.is_selector() && g.name != "GLOBAL")
            .take(3)
        {
            for node in g.all.iter().take(15) {
                proxy_items.push(
                    CommandItem::new()
                        .label(format!("{} → {node}", g.name))
                        .checked(node == &g.now),
                );
                proxy_disp.push(PaletteDispatch::SelectProxy {
                    group: g.name.clone(),
                    node: node.clone(),
                });
            }
        }
        if !proxy_items.is_empty() {
            groups.push(
                CommandGroup::new()
                    .label(i18n.command_group_proxies)
                    .items(proxy_items),
            );
            dispatches.push(proxy_disp);
        }

        // 4. Endpoints
        let mut ep_items = Vec::new();
        let mut ep_disp = Vec::new();
        for d in &store.discovered_endpoints {
            let active = store
                .active_endpoint
                .as_ref()
                .is_some_and(|a| a.id == d.endpoint.id);
            ep_items.push(
                CommandItem::new()
                    .label(format!(
                        "{} ({})",
                        d.endpoint.short_label(),
                        d.endpoint.transport.transport_badge()
                    ))
                    .checked(active),
            );
            ep_disp.push(PaletteDispatch::ConnectEndpoint(d.endpoint.clone()));
        }
        if !ep_items.is_empty() {
            groups.push(
                CommandGroup::new()
                    .label(i18n.command_group_endpoints)
                    .items(ep_items),
            );
            dispatches.push(ep_disp);
        }

        // 5. Actions
        groups.push(
            CommandGroup::new()
                .label(i18n.command_group_actions)
                .item(CommandItem::new().label(i18n.command_action_refresh_proxies))
                .item(CommandItem::new().label(i18n.command_action_toggle_sidebar)),
        );
        dispatches.push(vec![
            PaletteDispatch::RefreshProxies,
            PaletteDispatch::ToggleSidebar,
        ]);

        let store_sel = self.store.clone();
        let store_cancel = self.store.clone();
        let store_backdrop = self.store.clone();

        let mut cmd = Command::new(&self.command_state)
            .placeholder(i18n.command_palette_placeholder)
            .max_h(px(420.0))
            .on_select(move |idx, _window, cx| {
                if let Some(action) = dispatches
                    .get(idx.section)
                    .and_then(|sec| sec.get(idx.row))
                    .cloned()
                {
                    store_sel.update(cx, |s, cx| {
                        match action {
                            PaletteDispatch::Navigate(page) => s.set_nav_page(page, cx),
                            PaletteDispatch::Mode(mode) => s.set_routing_mode(mode, cx),
                            PaletteDispatch::SelectProxy { group, node } => {
                                s.select_proxy(group, node, cx)
                            }
                            PaletteDispatch::ConnectEndpoint(ep) => s.connect_endpoint(ep, cx),
                            PaletteDispatch::RefreshProxies => s.refresh_all_snapshot(cx),
                            PaletteDispatch::ToggleSidebar => s.toggle_sidebar(cx),
                        }
                        s.set_command_palette_open(false, cx);
                    });
                }
            })
            .on_cancel(move |_, cx| {
                store_cancel.update(cx, |s, cx| s.set_command_palette_open(false, cx));
            });

        for g in groups {
            cmd = cmd.group(g);
        }

        let cmd_panel = div()
            .w(px((viewport_w - 48.0).clamp(300.0, 540.0)))
            .rounded(ui_rem(tk::RADIUS_CARD))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(cmd);

        let reduce_motion = store.preferences.reduce_motion;
        div()
            .id("command-palette-backdrop")
            .absolute()
            .inset_0()
            .bg(black().opacity(0.32))
            .flex()
            .items_start()
            .justify_center()
            .pt(px(88.0))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                store_backdrop.update(cx, |s, cx| s.set_command_palette_open(false, cx));
            })
            .child(motion::animated(
                cmd_panel,
                reduce_motion,
                "command-palette-dialog",
                160,
                |el, d| el.opacity(d).mt(px(-10.0 * (1.0 - d))),
            ))
            .into_any_element()
    }
}

impl Render for ShellView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let system_dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        let (
            theme,
            zoom,
            reduce_motion,
            i18n,
            collapsed,
            page,
            health,
            mode,
            traffic,
            endpoint_label,
            palette_open,
            last_error,
            collision_report,
            can_control_tun,
            recovery_notice,
        ) = {
            let store = self.store.read(cx);
            let theme = ThemeColors::from_preferences(&store.preferences, system_dark);
            let zoom = store.preferences.clamped_zoom();
            let reduce_motion = store.preferences.reduce_motion;
            let i18n = I18nStrings::for_locale(store.preferences.effective_locale());
            let endpoint_label = store
                .active_endpoint
                .as_ref()
                .map(|e| e.short_label())
                .unwrap_or_else(|| i18n.status_disconnected.to_string());
            (
                theme,
                zoom,
                reduce_motion,
                i18n,
                store.sidebar_collapsed,
                store.nav_page,
                store.health.clone(),
                store.core_config.mode,
                store.latest_traffic,
                endpoint_label,
                store.command_palette_open,
                store.last_error.clone(),
                store.collision_report.clone(),
                store.capabilities.can_control_tun,
                store.sysproxy_recovery_notice.clone(),
            )
        };

        sync_component_theme(&theme, zoom, window, cx);

        let collapsed_w = if cfg!(target_os = "macos") {
            tk::SIDEBAR_COLLAPSED_W_MACOS
        } else {
            tk::SIDEBAR_COLLAPSED_W
        };
        let collapse_threshold = if cfg!(target_os = "macos") {
            tk::MACOS_TRAFFIC_LIGHT_SAFE_W
        } else {
            tk::SIDEBAR_COLLAPSE_THRESHOLD
        };
        let expanded_w = self.store.read(cx).preferences.clamped_sidebar_width();

        let (sidebar_w, label_opacity, show_expanded_chrome) = if self.sidebar_resizing {
            if let Some(drag_w) = self.sidebar_drag_width {
                let opacity = ((drag_w - 116.0) / 40.0).clamp(0.0, 1.0);
                (drag_w, opacity, drag_w > collapse_threshold + 28.0)
            } else {
                let w = if collapsed { collapsed_w } else { expanded_w };
                (w, if collapsed { 0.0 } else { 1.0 }, !collapsed)
            }
        } else {
            let sidebar_sample = self.sidebar_spring.sample(
                if collapsed { 0.0 } else { 1.0 },
                4,
                reduce_motion,
                window,
                cx,
            );
            let w = collapsed_w + (expanded_w - collapsed_w) * sidebar_sample.value;
            let opacity = motion::folder_content_opacity(sidebar_sample.value, !collapsed);
            (w, opacity, !collapsed && sidebar_sample.value > 0.25)
        };

        let logo_hover_t = if !show_expanded_chrome {
            self.sidebar_logo_spring
                .sample(
                    if self.sidebar_logo_hovered { 1.0 } else { 0.0 },
                    2,
                    reduce_motion,
                    window,
                    cx,
                )
                .value
        } else {
            0.0
        };

        let viewport_w: f32 = window.viewport_size().width.into();
        let content_w = (viewport_w - sidebar_w).max(320.0);
        let show_client_controls = platform::window_uses_client_controls(window);

        let health_label = match &health {
            EndpointHealth::Connected => i18n.status_connected,
            EndpointHealth::Reconnecting => i18n.status_reconnecting,
            EndpointHealth::RequiresSecret => i18n.status_requires_secret,
            EndpointHealth::Disconnected => i18n.status_disconnected,
            EndpointHealth::Error(_) => i18n.status_error,
        };

        let full_height_virtualized = matches!(
            page,
            NavPage::Proxies | NavPage::Connections | NavPage::Rules | NavPage::Logs
        );
        let has_top_banners = last_error.is_some() || collision_report.is_some();
        let main_body = match page {
            NavPage::Home => render_home(&self.store, content_w, &theme, i18n, window, cx),
            NavPage::Proxies => {
                render_proxies(&self.store, &self.proxy_search, content_w, &theme, i18n, cx)
            }
            NavPage::Profiles => render_profiles(
                &self.store,
                &self.profiles_inputs,
                content_w,
                &theme,
                i18n,
                window,
                cx,
            ),
            NavPage::Connections => render_connections(
                &self.store,
                &self.connections_search,
                &self.connections_table,
                content_w,
                &theme,
                i18n,
                cx,
            ),
            NavPage::Rules => render_rules(
                &self.store,
                &self.rules_search,
                content_w,
                &theme,
                i18n,
                cx,
            ),
            NavPage::Logs => render_logs(&self.store, &self.logs_search, &theme, i18n, cx),
            NavPage::Settings => render_settings(
                &self.store,
                &self.settings_inputs,
                content_w,
                &theme,
                i18n,
                cx,
            ),
        };

        let store_nav = self.store.clone();
        let store_status = self.store.clone();
        let store_toggle = self.store.clone();
        let tooltip_colors = theme.tooltip_colors();
        let page_index = NavPage::ALL.iter().position(|&p| p == page).unwrap_or(0);
        let toggle_tip = format!(
            "{} ({})",
            if collapsed {
                i18n.sidebar_expand
            } else {
                i18n.sidebar_collapse
            },
            platform::shortcut_hint("B")
        );

        let sidebar = theme.sidebar_bg();
        let sidebar_bgs = [sidebar, sidebar.blend(theme.sidebar_hover_bg())];
        let nav_radius = if show_expanded_chrome {
            tk::RADIUS
        } else {
            tk::NAV_COLLAPSED_RADIUS
        };
        let nav_text = ThemeColors::readable_on(theme.text_muted, sidebar_bgs);
        let nav_active = ThemeColors::readable_on(theme.accent, [theme.control_selection_bg()]);
        let top_safe_pt = if cfg!(target_os = "macos") {
            ui_px(36.0, window).max(px(36.0))
        } else {
            px(8.0)
        };

        div()
            .id("rclash-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .bg(theme.canvas_bg())
            .text_color(theme.text_primary)
            .font_family(platform::DEFAULT_UI_FONT)
            .flex()
            // Bind GPUI keyboard actions
            .on_action(cx.listener(|this, _: &ToggleCommandPalette, window, cx| {
                this.toggle_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.store.update(cx, |s, cx| s.toggle_sidebar(cx));
            }))
            .on_action(cx.listener(|this, _: &NavigateHome, _, cx| {
                this.store.update(cx, |s, cx| s.set_nav_page(NavPage::Home, cx));
            }))
            .on_action(cx.listener(|this, _: &NavigateProxies, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_nav_page(NavPage::Proxies, cx));
            }))
            .on_action(cx.listener(|this, _: &NavigateProfiles, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_nav_page(NavPage::Profiles, cx));
            }))
            .on_action(cx.listener(|this, _: &NavigateConnections, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_nav_page(NavPage::Connections, cx));
            }))
            .on_action(cx.listener(|this, _: &NavigateRules, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_nav_page(NavPage::Rules, cx));
            }))
            .on_action(cx.listener(|this, _: &NavigateLogs, _, cx| {
                this.store.update(cx, |s, cx| s.set_nav_page(NavPage::Logs, cx));
            }))
            .on_action(cx.listener(|this, _: &NavigateSettings, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_nav_page(NavPage::Settings, cx));
            }))
            .on_action(cx.listener(|this, _: &SetModeRule, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_routing_mode(RoutingMode::Rule, cx));
            }))
            .on_action(cx.listener(|this, _: &SetModeGlobal, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_routing_mode(RoutingMode::Global, cx));
            }))
            .on_action(cx.listener(|this, _: &SetModeDirect, _, cx| {
                this.store
                    .update(cx, |s, cx| s.set_routing_mode(RoutingMode::Direct, cx));
            }))
            .on_action(cx.listener(|this, _: &RefreshProxies, _, cx| {
                this.store.update(cx, |s, cx| s.refresh_all_snapshot(cx));
            }))
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if !this.sidebar_resizing {
                    return;
                }
                let x: f32 = ev.position.x.into();
                let is_collapsed = this.store.read(cx).sidebar_collapsed;
                if !is_collapsed {
                    if x < collapse_threshold {
                        this.sidebar_resizing = false;
                        this.sidebar_drag_width = None;
                        this.sidebar_logo_hovered = false;
                        let frac = ((x.max(collapsed_w) - collapsed_w)
                            / (expanded_w - collapsed_w).max(1.0))
                        .clamp(0.0, 1.0);
                        this.sidebar_spring
                            .seed_position(frac, cx.background_executor().now());
                        this.store
                            .update(cx, |s, cx| s.set_sidebar_collapsed(true, cx));
                    } else {
                        this.sidebar_drag_width =
                            Some(x.clamp(collapse_threshold, tk::SIDEBAR_MAX_W));
                    }
                } else if x > 128.0 {
                    this.store
                        .update(cx, |s, cx| s.set_sidebar_collapsed(false, cx));
                    this.sidebar_drag_width =
                        Some(x.clamp(tk::SIDEBAR_MIN_EXPANDED_W, tk::SIDEBAR_MAX_W));
                } else {
                    this.sidebar_drag_width = Some(x.clamp(collapsed_w, 128.0));
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.finish_sidebar_resize(cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.finish_sidebar_resize(cx);
                }),
            )
            // Left Collapsible & Resizable Sidebar (ZMark edge-to-edge frameless rail)
            .child(
                div()
                    .relative()
                    .h_full()
                    .flex_shrink_0()
                    .child(
                        div()
                            .w(px(sidebar_w))
                            .h_full()
                            .bg(theme.sidebar_bg())
                            .border_r_1()
                            .border_color(theme.card_border())
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(ui_rem(6.0))
                                    // Top drag area for macOS traffic lights + sidebar toggle / logo
                                    .child(
                                        div()
                                            .pt(top_safe_pt)
                                            .min_h(top_safe_pt + ui_px(tk::NAV_ITEM_H + 4.0, window))
                                            .when(show_expanded_chrome, |el| {
                                                el.pl(ui_rem(16.0)).pr(ui_rem(8.0))
                                            })
                                            .when(!show_expanded_chrome, |el| el.px(ui_rem(8.0)))
                                            .pb(ui_rem(4.0))
                                            .flex()
                                            .items_center()
                                            .when(show_expanded_chrome, |el| {
                                                let s_tog = store_toggle.clone();
                                                let tip = toggle_tip.clone();
                                                el.justify_between()
                                                    .child(
                                                        div()
                                                            .id("sidebar-brand-drag")
                                                            .flex_1()
                                                            .min_w_0()
                                                            .opacity(label_opacity)
                                                            .flex()
                                                            .items_center()
                                                            .gap(ui_rem(7.5))
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, window, _| {
                                                                    window.start_window_move();
                                                                },
                                                            )
                                                            .child(render_brand_symbol(
                                                                tk::SIDEBAR_BRAND_ICON,
                                                                &theme,
                                                            ))
                                                            .child(
                                                                div()
                                                                    .text_size(ui_rem(
                                                                        tk::SIDEBAR_BRAND_TEXT,
                                                                    ))
                                                                    .font_weight(
                                                                        FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(theme.text_primary)
                                                                    .truncate()
                                                                    .child("Rclash"),
                                                            ),
                                                    )
                                                    .child(render_icon_button_sized(
                                                        "toggle-sidebar-btn",
                                                        "icons/panel-left-close.svg",
                                                        tk::SIDEBAR_TOGGLE_ICON,
                                                        tip,
                                                        false,
                                                        &theme,
                                                        move |_, _, cx| {
                                                            s_tog.update(cx, |s, cx| {
                                                                s.toggle_sidebar(cx);
                                                            });
                                                        },
                                                    ))
                                            })
                                            .when(!show_expanded_chrome, |el| {
                                                let tip = toggle_tip.clone();
                                                let hover_bg = theme.sidebar_hover_bg();
                                                el.justify_center().child(
                                                    div()
                                                        .id("toggle-sidebar-btn")
                                                        .size(ui_rem(tk::NAV_ITEM_H))
                                                        .rounded(ui_rem(tk::RADIUS))
                                                        .relative()
                                                        .cursor_pointer()
                                                        .bg(if self.sidebar_logo_hovered {
                                                            hover_bg
                                                        } else {
                                                            transparent_black()
                                                        })
                                                        .on_hover(cx.listener(
                                                            |this, hovered: &bool, _, cx| {
                                                                this.sidebar_logo_hovered =
                                                                    *hovered;
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .tooltip(move |_w, cx| {
                                                            let t = tip.clone();
                                                            cx.new(|_| {
                                                                TooltipView::new(t, tooltip_colors)
                                                            })
                                                            .into()
                                                        })
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(|this, _, _, cx| {
                                                                this.sidebar_logo_hovered = false;
                                                                this.store.update(cx, |s, cx| {
                                                                    s.toggle_sidebar(cx);
                                                                });
                                                            }),
                                                        )
                                                        .child(
                                                            div()
                                                                .absolute()
                                                                .inset_0()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .opacity(1.0 - logo_hover_t)
                                                                .child(render_brand_symbol(
                                                                    tk::SIDEBAR_BRAND_ICON,
                                                                    &theme,
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .absolute()
                                                                .inset_0()
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .opacity(logo_hover_t)
                                                                .child(svg_icon(
                                                                    "icons/panel-left-open.svg",
                                                                    tk::SIDEBAR_TOGGLE_ICON,
                                                                    theme.text_primary,
                                                                )),
                                                        ),
                                                )
                                            }),
                                    )
                            // Navigation items with sliding SlideThumb (outer px, inner relative box)
                            .child(
                                div()
                                    .px(ui_rem(tk::GAP_COMPACT))
                                    .flex()
                                    .justify_center()
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .when(!show_expanded_chrome, |el| {
                                                el.max_w(ui_rem(tk::NAV_COLLAPSED_W))
                                            })
                                            .flex()
                                            .flex_col()
                                            .gap(ui_rem(tk::NAV_GAP))
                                            .child(
                                                SlideThumb::new(
                                                    "shell_nav_thumb",
                                                    page_index,
                                                    SlotLayout::Column {
                                                        height: tk::NAV_ITEM_H,
                                                    },
                                                    div()
                                                        .size_full()
                                                        .rounded(ui_rem(nav_radius))
                                                        .bg(theme.control_selection_bg())
                                                        .border_1()
                                                        .border_color(theme.accent.opacity(
                                                            if theme.is_dark { 0.22 } else { 0.14 },
                                                        )),
                                                )
                                                .inset(0.0)
                                                .gap(tk::NAV_GAP)
                                                .reduce_motion(reduce_motion),
                                            )
                                            .children(Self::nav_items(i18n).into_iter().enumerate().map(
                                                |(idx, (item_page, label, icon_path))| {
                                                    let active = page == item_page;
                                                    let s_c = store_nav.clone();
                                                    let hover_bg = theme.sidebar_hover_bg();
                                                    let tip_label = format!(
                                                        "{label} ({})",
                                                        platform::shortcut_hint(&(idx + 1).to_string())
                                                    );
                                                    div()
                                                        .id(("nav", item_page as usize))
                                                        .w_full()
                                                        .h(ui_rem(tk::NAV_ITEM_H))
                                                        .flex_shrink_0()
                                                        .focusable()
                                                        .tab_stop(true)
                                                        .border_1()
                                                        .border_color(transparent_black())
                                                        .focus_visible(|s| s.border_color(nav_active))
                                                        .px(ui_rem(10.0))
                                                        .rounded(ui_rem(nav_radius))
                                                        .cursor_pointer()
                                                        .flex()
                                                        .items_center()
                                                        .when(!show_expanded_chrome, |el| {
                                                            el.justify_center().px(px(0.0))
                                                        })
                                                        .gap(ui_rem(10.0))
                                                        .when(!active, |el| {
                                                            el.hover(move |s| {
                                                                s.bg(hover_bg)
                                                                    .text_color(theme.text_primary)
                                                            })
                                                        })
                                                        .when(collapsed, |el| {
                                                            let t = tip_label.clone();
                                                            el.tooltip(move |_w, cx| {
                                                                let text = t.clone();
                                                                cx.new(|_| {
                                                                    TooltipView::new(
                                                                        text,
                                                                        tooltip_colors,
                                                                    )
                                                                })
                                                                .into()
                                                            })
                                                        })
                                                        .on_click(move |_, _, cx| {
                                                            s_c.update(cx, |s, cx| {
                                                                s.set_nav_page(item_page, cx);
                                                            });
                                                        })
                                                        .child(svg_icon(
                                                            icon_path,
                                                            tk::SIDEBAR_NAV_ICON,
                                                            if active {
                                                                nav_active
                                                            } else {
                                                                nav_text
                                                             },
                                                        ))
                                                        .when(show_expanded_chrome, |el| {
                                                            el.child(
                                                                div()
                                                                    .min_w_0()
                                                                    .truncate()
                                                                    .opacity(label_opacity)
                                                                    .text_size(ui_rem(tk::TEXT_NAV))
                                                                    .font_weight(if active {
                                                                        FontWeight::SEMIBOLD
                                                                    } else {
                                                                        FontWeight::NORMAL
                                                                    })
                                                                    .text_color(if active {
                                                                        nav_active
                                                                    } else {
                                                                        nav_text
                                                                    })
                                                                    .whitespace_nowrap()
                                                                    .child(label),
                                                            )
                                                        })
                                                },
                                            )),
                                    ),
                            ),
                    )
                    // Bottom runtime status anchor (compact 2-row summary)
                    .child(
                        div()
                            .p(ui_rem(8.0))
                            .border_t_1()
                            .border_color(theme.card_border())
                            .child({
                                let ep_tip = endpoint_label.clone();
                                let mode_str = mode.as_mihomo_str().to_uppercase();
                                let sub_tip = if collapsed {
                                    format!(
                                        "{health_label} · {mode_str} · {}",
                                        format_speed_fixed(traffic.up, traffic.down)
                                    )
                                } else {
                                    format!(
                                        "{health_label} · {mode_str} · {}",
                                        i18n.sidebar_status_tip
                                    )
                                };
                                with_tooltip(
                                    div()
                                        .id("sidebar-status-anchor")
                                        .focusable()
                                        .tab_stop(true)
                                        .border_1()
                                        .border_color(transparent_black())
                                        .focus_visible(|s| s.border_color(nav_text))
                                        .px(ui_rem(10.0))
                                        .py(ui_rem(8.0))
                                        .rounded(ui_rem(tk::RADIUS))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.sidebar_hover_bg()))
                                        .on_click(move |_, _, cx| {
                                            store_status.update(cx, |s, cx| {
                                                s.set_nav_page(NavPage::Profiles, cx);
                                            });
                                        })
                                        .flex()
                                        .flex_col()
                                        .gap(ui_rem(3.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .when(!show_expanded_chrome, |el| el.justify_center())
                                                .gap(ui_rem(6.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .min_w_0()
                                                        .gap(ui_rem(6.0))
                                                        .child(motion::pulsing_dot(
                                                            "sidebar-health-dot",
                                                            6.0,
                                                            theme.health_dot_color(&health),
                                                            matches!(
                                                                health,
                                                                EndpointHealth::Reconnecting
                                                            ),
                                                            reduce_motion,
                                                        ))
                                                        .when(show_expanded_chrome, |el| {
                                                            el.child(
                                                                div()
                                                                    .opacity(label_opacity)
                                                                    .text_size(ui_rem(tk::TEXT_BODY))
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(ThemeColors::readable_on(theme.text_primary, sidebar_bgs))
                                                                    .truncate()
                                                                    .child(endpoint_label),
                                                            )
                                                        }),
                                                )
                                                .when(show_expanded_chrome, |el| {
                                                    el.child(
                                                        div()
                                                            .opacity(label_opacity)
                                                            .font_family(
                                                                platform::DEFAULT_MONO_FONT,
                                                            )
                                                            .text_size(ui_rem(10.0))
                                                            .text_color(nav_text)
                                                            .flex_shrink_0()
                                                            .child(mode_str),
                                                    )
                                                }),
                                        )
                                        .when(show_expanded_chrome, |el| {
                                            el.child(
                                                div()
                                                    .opacity(label_opacity)
                                                    .truncate()
                                                    .pl(ui_rem(12.0))
                                                    .font_family(platform::DEFAULT_MONO_FONT)
                                                    .text_size(ui_rem(tk::TEXT_SMALL))
                                                    .text_color(nav_text)
                                                    .child(format_speed_fixed(
                                                        traffic.up,
                                                        traffic.down,
                                                    )),
                                            )
                                        }),
                                    ep_tip,
                                    Some(sub_tip),
                                    tooltip_colors,
                                )
                            }),
                    ),
                    )
                    // Right-edge resize handle
                    .child(
                        with_tooltip(
                            div()
                                .id("sidebar-resize-handle")
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(px(-4.0))
                                .w(px(8.0))
                                .cursor(CursorStyle::ResizeLeftRight)
                                .flex()
                                .justify_center()
                                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                    this.sidebar_handle_hovered = *hovered;
                                    cx.notify();
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        if ev.click_count >= 2 {
                                            this.sidebar_resizing = false;
                                            this.sidebar_drag_width = None;
                                            this.store.update(cx, |s, cx| {
                                                s.set_sidebar_width(tk::SIDEBAR_W, cx);
                                                s.set_sidebar_collapsed(false, cx);
                                            });
                                            cx.notify();
                                        } else {
                                            this.sidebar_resizing = true;
                                            this.sidebar_drag_width = Some(sidebar_w);
                                            cx.notify();
                                        }
                                    }),
                                )
                                .child(
                                    div().w(px(2.0)).h_full().bg(if self.sidebar_resizing {
                                        theme.accent.opacity(0.8)
                                    } else if self.sidebar_handle_hovered {
                                        theme.accent.opacity(0.42)
                                    } else {
                                        transparent_black()
                                    }),
                                ),
                            i18n.sidebar_resize_tip,
                            None,
                            tooltip_colors,
                        ),
                    ),
            )
            // Main Right Column (Top bar removed — page headers handle title + drag)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(theme.canvas_bg())
                    .relative()
                    .flex()
                    .flex_col()
                    .child({
                        let s_err_dismiss = self.store.clone();
                        let error_banner = last_error.clone().map(|err_msg| {
                            card(&theme)
                                .id("global-error-banner")
                                .w_full()
                                .border_color(theme.health_error.opacity(0.35))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(ui_rem(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(ui_rem(3.0))
                                        .child(
                                            div()
                                                .text_size(ui_rem(tk::TEXT_LABEL))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.destructive_text())
                                                .child(i18n.error_banner_title),
                                        )
                                        .child(
                                            div()
                                                .text_size(ui_rem(tk::TEXT_SMALL))
                                                .text_color(theme.text_primary)
                                                .child(err_msg),
                                        ),
                                )
                                .child(render_icon_button(
                                    "global-error-dismiss",
                                    "icons/x.svg",
                                    i18n.home_collision_dismiss,
                                    false,
                                    &theme,
                                    move |_, _, cx| {
                                        s_err_dismiss.update(cx, |s, cx| {
                                            s.clear_error(cx);
                                        });
                                    },
                                ))
                                .into_any_element()
                        });
                        let collision_banner = collision_report.clone().map(|rep| {
                            let suggested = rep.suggested_port;
                            let has_port_in_use = rep
                                .collisions
                                .iter()
                                .any(|c| matches!(c, CollisionKind::PortInUse { .. }));
                            let has_tun_in_use = rep
                                .collisions
                                .iter()
                                .any(|c| matches!(c, CollisionKind::TunInterfaceInUse { .. }));
                            let summary = rep
                                .collisions
                                .iter()
                                .map(|c| match c {
                                    CollisionKind::PortInUse {
                                        port,
                                        suggested_port,
                                    } => {
                                        format!("Port {port} busy (suggested {suggested_port})")
                                    }
                                    CollisionKind::ClashVergeRunning { endpoint_hint } => {
                                        format!("Clash Verge active ({endpoint_hint})")
                                    }
                                    CollisionKind::TunInterfaceInUse { device } => {
                                        format!("TUN device busy ({device})")
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join(" / ");
                            let s_switch = self.store.clone();
                            let s_force = self.store.clone();
                            let s_retry_tun = self.store.clone();
                            let s_ext = self.store.clone();
                            let s_dismiss = self.store.clone();
                            card(&theme)
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(ui_rem(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(ui_rem(4.0))
                                        .child(
                                            div()
                                                .text_size(ui_rem(tk::TEXT_LABEL))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(theme.health_reconnecting)
                                                .child(i18n.home_collision_title),
                                        )
                                        .child(
                                            div()
                                                .text_size(ui_rem(tk::TEXT_SMALL))
                                                .text_color(theme.text_muted)
                                                .child(summary),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .flex_wrap()
                                        .gap(ui_rem(8.0))
                                        .when(has_port_in_use, |btns| {
                                            btns.child(render_primary_button(
                                                "collision-switch-port",
                                                format!(
                                                    "{} ({suggested})",
                                                    i18n.home_collision_switch_port
                                                ),
                                                &theme,
                                                move |_, _, cx| {
                                                    s_switch.update(cx, |s, cx| {
                                                        s.resolve_collision_switch_port(
                                                            suggested, cx,
                                                        );
                                                    });
                                                },
                                            ))
                                        })
                                        .when(!has_port_in_use && !has_tun_in_use, |btns| {
                                            btns.child(render_primary_button(
                                                "collision-start-anyway",
                                                i18n.home_collision_start_anyway,
                                                &theme,
                                                move |_, _, cx| {
                                                    s_force.update(cx, |s, cx| {
                                                        s.start_managed_core_force(cx);
                                                    });
                                                },
                                            ))
                                        })
                                        .when(has_tun_in_use && can_control_tun, |btns| {
                                            btns.child(render_primary_button(
                                                "collision-retry-tun",
                                                i18n.home_collision_retry_tun,
                                                &theme,
                                                move |_, _, cx| {
                                                    s_retry_tun.update(cx, |s, cx| {
                                                        s.dismiss_collision(cx);
                                                        s.clear_error(cx);
                                                        s.toggle_tun(cx);
                                                    });
                                                },
                                            ))
                                        })
                                        .when(!has_tun_in_use, |btns| {
                                            btns.child(render_secondary_button(
                                                "collision-use-external",
                                                i18n.home_collision_use_external,
                                                &theme,
                                                move |_, _, cx| {
                                                    s_ext.update(cx, |s, cx| {
                                                        s.dismiss_collision(cx);
                                                        s.set_nav_page(NavPage::Profiles, cx);
                                                    });
                                                },
                                            ))
                                        })
                                        .child(render_destructive_button(
                                            "collision-dismiss",
                                            i18n.home_collision_dismiss,
                                            &theme,
                                            move |_, _, cx| {
                                                s_dismiss.update(cx, |s, cx| {
                                                    s.dismiss_collision(cx);
                                                });
                                            },
                                        )),
                                )
                                .into_any_element()
                        });
                        div()
                            .px(ui_rem(tk::CONTENT_PAD))
                            .when(show_client_controls && has_top_banners, |el| el.pt(px(36.0)))
                            .when(!show_client_controls && has_top_banners, |el| el.pt(ui_rem(10.0)))
                            .flex()
                            .flex_col()
                            .child(
                                motion::collapsible(
                                    "global-error-banner-collapse",
                                    last_error.is_some(),
                                    content_w,
                                    2.0 * tk::CONTENT_PAD,
                                    reduce_motion,
                                    error_banner,
                                )
                                .gap_top(4.0),
                            )
                            .child(
                                motion::collapsible(
                                    "home-collision-banner-collapse",
                                    collision_report.is_some(),
                                    content_w,
                                    2.0 * tk::CONTENT_PAD,
                                    reduce_motion,
                                    collision_banner,
                                )
                                .gap_top(8.0),
                            )
                    })
                    .child(
                        div()
                            .id("main-scroll-area")
                            .flex_1()
                            .min_h_0()
                            .when(show_client_controls && !has_top_banners, |el| el.pt(px(32.0)))
                            .when(full_height_virtualized, |el| {
                                el.flex().flex_col().overflow_hidden()
                            })
                            .when(!full_height_virtualized, |el| el.overflow_y_scroll())
                            .child(motion::animated(
                                div()
                                    .w_full()
                                    .when(full_height_virtualized, |el| {
                                        el.flex_1().min_h_0().flex().flex_col()
                                    })
                                    .child(main_body),
                                reduce_motion,
                                format!("nav_page_{:?}", page),
                                150,
                                move |el, d| {
                                    let el = el.opacity(0.55 + 0.45 * d);
                                    if full_height_virtualized {
                                        el
                                    } else {
                                        el.pt(px(3.0 * (1.0 - d)))
                                    }
                                },
                            )),
                    )
                    .when(show_client_controls, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .h(px(32.0))
                                .bg(theme.canvas_bg())
                                .border_b_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .id("client-caption-drag")
                                        .flex_1()
                                        .h_full()
                                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                                            window.start_window_move();
                                        }),
                                )
                                .child(render_caption_buttons(&theme, i18n)),
                        )
                    }),
            )
            // Floating auto-dismissing crash recovery toast
            .when_some(recovery_notice, |el, _| {
                let s_toast_dismiss = self.store.clone();
                el.child(
                    div()
                        .absolute()
                        .bottom(ui_rem(18.0))
                        .right(ui_rem(20.0))
                        .max_w(ui_rem(380.0))
                        .child(motion::animated(
                            card(&theme)
                                .id("global-recovery-toast")
                                .py(ui_rem(10.0))
                                .px(ui_rem(14.0))
                                .shadow_lg()
                                .flex()
                                .items_center()
                                .gap(ui_rem(10.0))
                                .child(svg_icon("icons/check.svg", 15.0, theme.accent))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(ui_rem(tk::TEXT_BODY))
                                        .text_color(theme.text_primary)
                                        .child(i18n.home_sysproxy_recovered),
                                )
                                .child(render_icon_button(
                                    "global-recovery-toast-dismiss",
                                    "icons/x.svg",
                                    i18n.home_collision_dismiss,
                                    false,
                                    &theme,
                                    move |_, _, cx| {
                                        s_toast_dismiss.update(cx, |s, cx| {
                                            s.dismiss_sysproxy_recovery_notice(cx);
                                        });
                                    },
                                )),
                            reduce_motion,
                            "global-recovery-toast-anim",
                            180,
                            |c, d| c.opacity(d).mb(px(-8.0 * (1.0 - d))),
                        )),
                )
            })
            // Global Command Palette Modal
            .when(palette_open, |el| {
                el.child(self.render_command_palette(viewport_w, &theme, i18n, cx))
            })
    }
}

fn render_caption_buttons(theme: &ThemeColors, i18n: &'static I18nStrings) -> Div {
    let tooltip_colors = theme.tooltip_colors();
    div()
        .flex()
        .items_center()
        .h_full()
        .child(with_tooltip(
            div()
                .id("win-minimize")
                .w(px(tk::WIN_CAPTION_BTN_W))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg()))
                .on_click(|_, window, _| window.minimize_window())
                .child(svg_icon("icons/minus.svg", 14.0, theme.text_primary)),
            i18n.menu_window_minimize,
            None,
            tooltip_colors,
        ))
        .child(with_tooltip(
            div()
                .id("win-maximize")
                .w(px(tk::WIN_CAPTION_BTN_W))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg()))
                .on_click(|_, window, _| window.zoom_window())
                .child(svg_icon("icons/square.svg", 12.0, theme.text_primary)),
            i18n.menu_window_zoom,
            None,
            tooltip_colors,
        ))
        .child(with_tooltip(
            div()
                .id("win-close")
                .w(px(tk::WIN_CAPTION_BTN_W))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xc84b42).opacity(0.85)))
                .on_click(|_, window, cx| {
                    window.remove_window();
                    crate::state::handle_main_window_closed(cx);
                })
                .child(svg_icon("icons/x.svg", 14.0, theme.text_primary)),
            i18n.menu_window_close,
            None,
            tooltip_colors,
        ))
}
