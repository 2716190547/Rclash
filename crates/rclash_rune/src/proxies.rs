use super::Client;
use rclash_core::{
    config::ProxySortMode,
    formatting::format_delay,
    i18n::ZH_CN,
    models::{EndpointHealth, ProxyGroup, RoutingMode},
    theme::{NetworkSemanticColors, PaletteSpec, RgbColor},
};
use rclash_state::proxies as shared;
use rune::{col, el, row, text, text_input, Color, Cx, El, Pixels, ScrollSpec, TextStyle};
use std::sync::LazyLock;

// Mark UI's scalar tokens are independent of GPUI.
#[allow(dead_code, unexpected_cfgs)]
mod tk {
    include!("../../../vendor/mark-ui/src/tokens.rs");
    pub const PROXY_CARD_H: f32 = 56.;
    pub const QUICK_NODE_MIN_W: f32 = 204.;
    pub const NARROW_PAGE_W: f32 = 480.;
}

fn color(rgb: RgbColor) -> Color {
    Color::srgb(rgb.to_hex_u32())
}

fn symbol(dark: bool) -> &'static Pixels {
    fn decode(bytes: &[u8]) -> Pixels {
        let (w, h, data) = rune::image::svg_rgba(bytes, 128).expect("invalid Rclash brand SVG");
        Pixels::from_rgba(w, h, data)
    }
    static DARK: LazyLock<Pixels> = LazyLock::new(|| {
        decode(include_bytes!(
            "../../../assets/brand/rclash-symbol-dark-color.svg"
        ))
    });
    static LIGHT: LazyLock<Pixels> = LazyLock::new(|| {
        decode(include_bytes!(
            "../../../assets/brand/rclash-symbol-color.svg"
        ))
    });
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

struct Page<'a> {
    client: &'a Client,
    palette: PaletteSpec,
    colors: NetworkSemanticColors,
}

impl Page<'_> {
    fn header(&self) -> El {
        let p = self.palette;
        let mut switch = row()
            .padding(tk::TRACK_INSET)
            .radius(tk::RADIUS)
            .fill(color(p.pill_bg()));
        for (index, backend) in self.client.endpoints.iter().enumerate() {
            let active = self.client.active == index;
            let label = backend
                .endpoint()
                .map(|ep| ep.name.clone())
                .unwrap_or_else(|| format!("端点 {}", index + 1));
            let mut button = row()
                .key(format!("endpoint-{index}"))
                .role("radio")
                .checked(active)
                .label(label.clone())
                .focusable(true)
                .px(tk::CONTROL_PX)
                .h(tk::CONTROL_H)
                .center()
                .radius(tk::RADIUS_INNER)
                .on_press(move |s: &mut Client| {
                    if index != s.active || s.snapshot.is_none() {
                        s.connect(index);
                    }
                });
            if active {
                button = button.fill(color(p.surface));
            }
            switch = switch.child(
                button.child(
                    text(label)
                        .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                        .color(color(if active {
                            self.colors.route_proxy
                        } else {
                            p.text_muted
                        })),
                ),
            );
        }
        row()
            .w_full()
            .center_y()
            .gap(tk::GAP_COMPACT)
            .child(
                el().size(tk::NAV_ITEM_H, tk::NAV_ITEM_H)
                    .pixels(symbol(p.is_dark)),
            )
            .child(
                text("Rclash")
                    .font(TextStyle::new(tk::TEXT_TITLE, 700.))
                    .color(color(p.text_primary)),
            )
            .child(el().grow(1.))
            .child(switch)
    }

    fn modes(&self) -> El {
        let p = self.palette;
        let mut modes = row()
            .w_full()
            .gap(tk::GAP_INLINE)
            .padding(tk::TRACK_INSET)
            .radius(tk::RADIUS)
            .fill(color(p.pill_bg()));
        for (mode, label) in [
            (RoutingMode::Rule, ZH_CN.mode_rule),
            (RoutingMode::Global, ZH_CN.mode_global),
            (RoutingMode::Direct, ZH_CN.mode_direct),
        ] {
            let selected = self.client.config.mode == mode;
            let pending = self.client.session.pending_mode() == Some(mode);
            let mut item = row()
                .key(format!("mode-{}", mode.as_mihomo_str()))
                .role("radio")
                .checked(selected)
                .label(label)
                .focusable(true)
                .press_on_return()
                .grow(1.)
                .h(tk::CONTROL_H)
                .center()
                .radius(tk::RADIUS_INNER)
                .on_press(move |s: &mut Client| s.change_mode(mode));
            if selected {
                item = item.fill(color(p.surface));
            }
            modes = modes.child(
                item.child(
                    text(if pending {
                        format!("{label}…")
                    } else {
                        label.into()
                    })
                    .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                    .color(color(if selected {
                        self.colors.route_proxy
                    } else {
                        p.text_muted
                    })),
                ),
            );
        }
        modes
    }

    fn action(
        &self,
        key: String,
        label: &'static str,
        active: bool,
        run: impl Fn(&mut Client) + 'static,
    ) -> El {
        let p = self.palette;
        row()
            .key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .press_on_return()
            .center()
            .h(tk::CONTROL_H)
            .px(tk::GAP_COMPACT)
            .radius(tk::RADIUS)
            .fill(color(if active {
                p.accent.over(p.surface, 0.13)
            } else {
                p.surface
            }))
            .hover_border(color(p.accent))
            .on_press(run)
            .child(
                text(label)
                    .font(TextStyle::new(tk::TEXT_BODY, 500.))
                    .color(color(if active {
                        self.colors.route_proxy
                    } else {
                        p.text_primary
                    })),
            )
    }

    fn filters(&self) -> El {
        let p = self.palette;
        let prefs = &self.client.preferences;
        let label = match prefs.proxy_sort_mode {
            ProxySortMode::Default => ZH_CN.proxies_sort_default,
            ProxySortMode::NameAsc => ZH_CN.proxies_sort_name,
            ProxySortMode::DelayAsc => ZH_CN.proxies_sort_delay,
        };
        let search = text_input(&self.client.search, TextStyle::new(tk::TEXT_LABEL, 400.))
            .key("node-search")
            .single_line()
            .label(ZH_CN.proxies_search_placeholder)
            .placeholder(ZH_CN.proxies_search_placeholder, color(p.text_muted))
            .color(color(p.text_primary))
            .grow(1.)
            .shrink()
            .h(tk::CONTROL_H)
            .px(tk::CONTROL_PX)
            .radius(tk::RADIUS)
            .fill(color(p.surface))
            .border(1., color(p.border))
            .focus_border(color(p.accent))
            .on_edit(|s: &mut Client| &mut s.search);
        row()
            .w_full()
            .gap(tk::GAP_INLINE)
            .center_y()
            .child(search)
            .child(self.action(
                "sort".into(),
                label,
                prefs.proxy_sort_mode != ProxySortMode::Default,
                |s| {
                    s.preferences.proxy_sort_mode = match s.preferences.proxy_sort_mode {
                        ProxySortMode::Default => ProxySortMode::DelayAsc,
                        ProxySortMode::DelayAsc => ProxySortMode::NameAsc,
                        ProxySortMode::NameAsc => ProxySortMode::Default,
                    };
                    s.save_preferences();
                },
            ))
            .child(self.action(
                "hide-unavailable".into(),
                ZH_CN.proxies_hide_unavailable,
                prefs.hide_unavailable_proxies,
                |s| {
                    s.preferences.hide_unavailable_proxies =
                        !s.preferences.hide_unavailable_proxies;
                    s.save_preferences();
                },
            ))
    }

    fn node(
        &self,
        snapshot: &rclash_core::models::ProxiesSnapshot,
        group: &ProxyGroup,
        name: &str,
        width: f32,
    ) -> El {
        let p = self.palette;
        let node = snapshot.nodes.get(name);
        let selected = group.now == name;
        let pending = self.client.session.selections.pending(&group.name) == Some(name);
        let testing = self.client.session.delays.running.contains(name);
        let delay = snapshot.resolve_node_delay(name);
        let (value, ink) = if pending {
            ("切换中…".to_owned(), self.colors.route_proxy)
        } else if testing {
            (ZH_CN.proxies_testing.to_owned(), self.colors.route_proxy)
        } else if node.is_some_and(|n| !n.alive) && delay.is_none() {
            ("不可用".to_owned(), self.colors.health_error)
        } else {
            let ink = match delay {
                Some(1..=149) => self.colors.delay_fast,
                Some(150..=400) => self.colors.delay_medium,
                Some(401..) => self.colors.delay_slow,
                _ => self.colors.delay_timeout,
            };
            (format_delay(delay), ink)
        };
        let target = (group.name.clone(), name.to_owned());
        let tint = p
            .accent
            .over(p.surface, if p.is_dark { 0.20 } else { 0.13 });
        let card = row()
            .key(format!("node-{}-{name}", group.name))
            .w(width)
            .h(tk::PROXY_CARD_H)
            .center_y()
            .gap(tk::GAP_INLINE);
        let select = row()
            .grow(1.)
            .shrink()
            .h_full()
            .key(format!("choose-{}-{name}", group.name))
            .press_on_return()
            .role("radio")
            .label(format!("{} {name} {value}", group.name))
            .checked(selected)
            .focusable(true)
            .center_y()
            .radius(tk::RADIUS_CARD)
            .fill(color(if selected { tint } else { p.surface }))
            .border(
                1.,
                color(if selected {
                    p.accent.over(p.surface, 0.35)
                } else {
                    p.border
                }),
            )
            .hover_border(color(p.accent))
            .press_fill(color(tint))
            .on_press(move |s: &mut Client| s.select(target.0.clone(), target.1.clone()));
        let mut bar = el().w(2.5).h(tk::TABLE_ROW_H).radius(tk::TRACK_INSET);
        if selected {
            bar = bar.fill(color(p.accent));
        }

        let kind = node.map_or("Selector", |n| n.node_type.as_str());
        let details = col()
            .gap(tk::GAP_INLINE)
            .grow(1.)
            .shrink()
            .child(
                text(name.to_owned())
                    .font(TextStyle::new(
                        tk::TEXT_NAV,
                        if selected { 600. } else { 500. },
                    ))
                    .color(color(if selected {
                        self.colors.route_proxy
                    } else {
                        p.text_primary
                    })),
            )
            .child(
                text(kind.to_owned())
                    .font(TextStyle::new(tk::TEXT_BODY, 400.))
                    .color(color(p.text_muted)),
            );
        let select = select.child(bar).child(
            row()
                .center_y()
                .grow(1.)
                .shrink()
                .px(tk::CONTROL_PX)
                .gap(tk::GAP_INLINE)
                .child(details),
        );
        let target = name.to_owned();
        let test = row()
            .key(format!("delay-{}-{name}", group.name))
            .role("button")
            .label(format!("{} {name} {value}", ZH_CN.proxies_test_single_tip))
            .focusable(true)
            .press_on_return()
            .center()
            .h_full()
            .px(tk::GAP_COMPACT)
            .radius(tk::RADIUS)
            .hover_border(color(p.accent))
            .on_press(move |s: &mut Client| s.measure(std::slice::from_ref(&target)))
            .child(
                text(value)
                    .font(if pending || testing || delay.is_none() {
                        TextStyle::new(tk::TEXT_BODY, 500.)
                    } else {
                        TextStyle::new(tk::TEXT_BODY, 500.).mono()
                    })
                    .color(color(ink)),
            );
        card.child(select).child(test)
    }

    fn body(&self, width: f32) -> El {
        let p = self.palette;
        let mut list = col()
            .key("groups")
            .w_full()
            .grow(1.)
            .shrink()
            .gap(tk::SECTION_GAP)
            .scroll(ScrollSpec {
                stick_bottom: false,
            });
        let Some(snapshot) = &self.client.snapshot else {
            return list.center().child(
                text(if self.client.session.backend.is_none() {
                    ZH_CN.home_action_connect
                } else if self.client.error.is_some() {
                    "点击端点重试"
                } else {
                    ZH_CN.home_action_connecting
                })
                .color(color(p.text_muted)),
            );
        };
        if self.client.session.capabilities.allow_runtime_config_patch {
            list = list.child(self.modes());
        }
        if !snapshot.groups.iter().any(|g| !g.hidden && g.is_selector()) {
            return list
                .center()
                .child(text(ZH_CN.proxies_empty).color(color(p.text_muted)));
        }
        let columns = ((width + tk::GAP_COMPACT) / (tk::QUICK_NODE_MIN_W + tk::GAP_COMPACT))
            .floor()
            .max(1.) as usize;
        let tile_width = (width + tk::GAP_COMPACT) / columns as f32 - tk::GAP_COMPACT;
        list = list.child(self.filters());
        let prefs = &self.client.preferences;
        let resolver = snapshot.batch_resolver();
        let mut groups = shared::ordered_groups(snapshot, prefs);
        groups.retain(|g| g.is_selector());
        groups.sort_by_key(|g| {
            prefs
                .pinned_proxy_groups
                .iter()
                .position(|name| name == &g.name)
                .unwrap_or(usize::MAX)
        });
        let mut shown = 0;
        for group in groups {
            let indices = shared::indices(
                snapshot,
                group,
                self.client.search.text.trim(),
                &resolver,
                prefs,
            );
            if indices.is_empty() {
                continue;
            }
            shown += indices.len();
            let pinned = prefs.pinned_proxy_groups.contains(&group.name);
            let pin_target = group.name.clone();
            let test_target = group.name.clone();
            let heading = row()
                .center_y()
                .gap(tk::GAP_COMPACT)
                .child(
                    text(group.name.clone())
                        .font(TextStyle::new(tk::TEXT_SECTION, 600.))
                        .color(color(p.text_primary)),
                )
                .child(
                    text(indices.len().to_string())
                        .font(TextStyle::new(tk::TEXT_BODY, 500.).mono())
                        .color(color(p.text_muted)),
                );
            let heading =
                heading
                    .w_full()
                    .child(el().grow(1.))
                    .child(self.action(
                        format!("pin-{}", group.name),
                        if pinned {
                            ZH_CN.proxies_unpin
                        } else {
                            ZH_CN.proxies_pin
                        },
                        pinned,
                        move |s| {
                            shared::toggle_pin(&mut s.preferences, pin_target.clone());
                            s.save_preferences();
                        },
                    ))
                    .child(self.action(
                        format!("measure-{}", group.name),
                        ZH_CN.proxies_test_delay,
                        false,
                        move |s| {
                            let Some(group) = s.snapshot.as_ref().and_then(|snap| {
                                snap.groups.iter().find(|g| g.name == test_target)
                            }) else {
                                return;
                            };
                            let names = group.all.clone();
                            s.measure(&names);
                        },
                    ));
            let mut section = col()
                .key(format!("group-{}", group.name))
                .w_full()
                .gap(tk::GAP_COMPACT)
                .child(heading);
            for (i, chunk) in indices.chunks(columns).enumerate() {
                let mut line = row()
                    .key(format!("row-{}-{i}", group.name))
                    .gap(tk::GAP_COMPACT);
                for &index in chunk {
                    line = line.child(self.node(snapshot, group, &group.all[index], tile_width));
                }
                section = section.child(line);
            }
            list = list.child(section);
        }
        if shown == 0 {
            list = list.child(text(ZH_CN.proxies_empty).color(color(p.text_muted)));
        }
        list
    }
}

pub(super) fn view(client: &Client, cx: &mut Cx<Client>) -> El {
    let palette = PaletteSpec::resolve("default", cx.system_dark());
    let colors = palette.network_colors();
    let page = Page {
        client,
        palette,
        colors,
    };
    let width = cx.window_size().0;
    let pad = if width < tk::NARROW_PAGE_W {
        tk::CARD_PX
    } else {
        tk::CONTENT_PAD
    };
    let health = match client.session.health {
        EndpointHealth::Connected => ZH_CN.status_connected,
        EndpointHealth::Disconnected => ZH_CN.status_disconnected,
        EndpointHealth::Reconnecting => ZH_CN.status_reconnecting,
        EndpointHealth::RequiresSecret => ZH_CN.status_requires_secret,
        EndpointHealth::Error(_) => ZH_CN.status_error,
    };
    let status = if let Some(error) = &client.error {
        text(error.clone()).color(color(colors.health_error))
    } else {
        text(format!("端点{health} · 本机未接管")).color(color(palette.text_muted))
    };
    col()
        .w_full()
        .h_full()
        .padding(pad)
        .pt(tk::HEADER_H)
        .gap(tk::SECTION_GAP)
        .fill(color(palette.bg))
        .child(page.header())
        .child(page.body(width - pad * 2.))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(tk::GAP_INLINE)
                .child(status.shrink().font(TextStyle::new(tk::TEXT_BODY, 400.)))
                .child(el().grow(1.))
                .child(
                    row()
                        .key("toggle-endpoint")
                        .role("button")
                        .focusable(true)
                        .h(tk::CONTROL_H)
                        .center()
                        .px(tk::CONTROL_PX)
                        .on_press(|s: &mut Client| {
                            if s.session.backend.is_some() {
                                s.disconnect();
                            } else {
                                s.connect(s.active);
                            }
                        })
                        .child(
                            text(if client.session.backend.is_some() {
                                ZH_CN.home_action_disconnect
                            } else {
                                ZH_CN.home_action_connect
                            })
                            .color(color(colors.route_proxy)),
                        ),
                ),
        )
}
