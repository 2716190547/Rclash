use super::{
    shell::{color, tk, Page},
    Client,
};
use crate::{
    icons,
    ui::{
        self, badge, button, card, icon_el, label, mono_label, motion, press_feel, segmented,
        switch, ButtonKind,
    },
};
use rclash_backend::proxy_chain;
use rclash_core::{
    config::{ProxySortMode, ProxyViewMode},
    formatting::format_delay,
    models::{ProxiesSnapshot, ProxyGroup, RoutingMode},
};
use rclash_state::{proxies as shared, ProviderKind};
use rune::{col, el, row, Color, Curve, Easing, El, GrowthSpec, ScrollSpec, Transition};
use std::sync::Arc;

const PROXY_ROW_H: f32 = 36.0;

impl Page<'_> {
    pub(super) fn modes(&self) -> El {
        let p = self.palette;
        let s = self.client;
        let mut modes = row().w_full().items_center().gap(10.0);
        if s.session.capabilities.allow_runtime_config_patch {
            modes = modes.child(
                segmented::<Client, RoutingMode>(
                    "proxy-mode-segments",
                    s.config.mode,
                    [
                        ("proxy-mode-rule", RoutingMode::Rule, self.strings.mode_rule),
                        (
                            "proxy-mode-global",
                            RoutingMode::Global,
                            self.strings.mode_global,
                        ),
                        (
                            "proxy-mode-direct",
                            RoutingMode::Direct,
                            self.strings.mode_direct,
                        ),
                    ],
                    true,
                    p,
                    |s, mode| s.change_mode(mode),
                )
                .max_w(420.0),
            );
        }
        if let Some(pending) = s.session.pending_mode() {
            let title = match pending {
                RoutingMode::Rule => self.strings.mode_rule,
                RoutingMode::Global => self.strings.mode_global,
                RoutingMode::Direct => self.strings.mode_direct,
            };
            modes = modes.child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(ui::spinner("proxy-mode-spin", 14.0, color(p.accent)))
                    .child(label(format!("{title}…"), 11.5, 400.0, color(p.text_muted))),
            );
        }
        modes
    }

    fn group_tab(&self, group: &ProxyGroup, active: bool) -> El {
        let p = self.palette;
        let delay = self
            .client
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.resolve_proxy(&group.name).delay);
        let testing = self
            .client
            .session
            .delays
            .running
            .contains(group.now.as_str());
        let group_name = group.name.clone();
        let mut select = row()
            .key(format!("proxy-group-select-{}", group.name))
            .role("tab")
            .label(group.name.clone())
            .checked(active)
            .focusable(true)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h(50.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .radius(8.0)
            .continuous_corners()
            .hover_fill(if active {
                Color::TRANSPARENT
            } else {
                p.hover_bg()
            });
        if active {
            select = select.child(
                el().key("proxy-group-active-pill")
                    .matched("proxy-group-thumb")
                    .matched_in_place()
                    .matched_motion(motion::SNAP)
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(8.0)
                    .continuous_corners()
                    .fill(color(p.selection_bg())),
            );
        }
        select = select
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        label(
                            group.name.clone(),
                            13.0,
                            if active { 600.0 } else { 500.0 },
                            if active {
                                p.selection_text()
                            } else {
                                color(p.text_primary)
                            },
                        )
                        .truncate_fade(),
                    )
                    .child(
                        label(group.now.clone(), 10.5, 400.0, color(p.text_muted)).truncate_fade(),
                    ),
            )
            .child(mono_label(
                format_delay(delay),
                11.0,
                500.0,
                p.delay_color(delay),
            ))
            .on_press(move |s: &mut Client| {
                s.preferences.selected_proxy_group = Some(group_name.clone());
                s.save_preferences();
            });

        let test = {
            let names = group.all.clone();
            press_feel(
                el().key(format!("proxy-group-test-{}", group.name))
                    .role("button")
                    .label(format!(
                        "{} {}",
                        self.strings.proxies_test_delay, group.name
                    ))
                    .focusable(true)
                    .size(32.0, 32.0)
                    .radius(7.0)
                    .center()
                    .hover_fill(p.control_bg())
                    .child(if testing {
                        ui::spinner(
                            format!("proxy-group-spin-{}", group.name),
                            14.0,
                            color(p.accent),
                        )
                    } else {
                        icon_el(&icons::GAUGE, 14.0, color(p.text_muted))
                    }),
            )
            .on_press(move |s: &mut Client| s.measure(&names))
        };
        let pinned = self
            .client
            .preferences
            .pinned_proxy_groups
            .contains(&group.name);
        let pin_name = group.name.clone();
        let pin = press_feel(
            el().key(format!("proxy-group-pin-{}", group.name))
                .role("button")
                .label(if pinned {
                    self.strings.proxies_unpin
                } else {
                    self.strings.proxies_pin
                })
                .focusable(true)
                .size(30.0, 30.0)
                .radius(7.0)
                .center()
                .hover_fill(p.control_bg())
                .child(icon_el(
                    &icons::PIN,
                    13.0,
                    if pinned {
                        color(p.accent)
                    } else {
                        color(p.text_muted)
                    },
                )),
        )
        .on_press(move |s: &mut Client| {
            shared::toggle_pin(&mut s.preferences, pin_name.clone());
            s.save_preferences();
        });
        row()
            .w_full()
            .gap(2.0)
            .items_center()
            .child(select)
            .child(test)
            .child(pin)
    }

    fn group_chip(&self, group: &ProxyGroup, active: bool) -> El {
        let p = self.palette;
        let name = group.name.clone();
        let delay = self
            .client
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.resolve_proxy(&group.name).delay);
        press_feel(
            row()
                .key(format!("proxy-group-chip-{}", group.name))
                .role("tab")
                .label(group.name.clone())
                .checked(active)
                .focusable(true)
                .h(34.0)
                .px(10.0)
                .gap(7.0)
                .items_center()
                .radius(8.0)
                .continuous_corners()
                .fill(color(if active {
                    p.selection_bg()
                } else {
                    p.surface_alt()
                }))
                .hover_fill(if active {
                    color(p.selection_bg())
                } else {
                    p.control_hover_bg()
                })
                .child(label(
                    group.name.clone(),
                    12.0,
                    if active { 600.0 } else { 500.0 },
                    if active {
                        p.selection_text()
                    } else {
                        color(p.text_primary)
                    },
                ))
                .child(mono_label(
                    format_delay(delay),
                    10.5,
                    500.0,
                    p.delay_color(delay),
                )),
        )
        .on_press(move |s: &mut Client| {
            s.preferences.selected_proxy_group = Some(name.clone());
            s.save_preferences();
        })
    }

    fn group_panel(
        &self,
        groups: &[&ProxyGroup],
        active_name: &str,
        split: bool,
        height: f32,
    ) -> El {
        let p = self.palette;
        if split {
            let mut list = col().w_full().gap(4.0);
            for group in groups {
                list = list.child(self.group_tab(group, group.name == active_name));
            }
            card(p).w_full().padding(6.0).child(
                col()
                    .w_full()
                    .h((height - 150.0).max(240.0))
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(list),
            )
        } else {
            let mut chips = row().w_full().flex_wrap().gap(6.0);
            for group in groups {
                chips = chips.child(self.group_chip(group, group.name == active_name));
            }
            card(p).w_full().padding(10.0).child(chips)
        }
    }

    fn node_delay(&self, pending: bool, testing: bool, delay: Option<u32>) -> El {
        let p = self.palette;
        if pending {
            return mono_label("…", 12.0, 500.0, color(p.accent));
        }
        if testing {
            return row()
                .items_center()
                .gap(4.0)
                .child(ui::spinner("proxy-node-delay-spin", 12.0, color(p.accent)))
                .child(label(
                    self.strings.proxies_testing,
                    10.5,
                    500.0,
                    color(p.accent),
                ));
        }
        mono_label(format_delay(delay), 11.5, 500.0, p.delay_color(delay))
    }

    fn node(
        &self,
        snapshot: &ProxiesSnapshot,
        group: &ProxyGroup,
        name: &str,
        view_mode: ProxyViewMode,
    ) -> El {
        let p = self.palette;
        let node = snapshot.nodes.get(name);
        let selected = group.now == name;
        let pending = self.client.session.selections.pending(&group.name) == Some(name);
        let testing = self.client.session.delays.running.contains(name);
        let delay = snapshot.resolve_node_delay(name);
        let kind = node.map_or("Proxy", |node| node.node_type.as_str());
        let alive = node.is_none_or(|node| node.alive);
        let ink = if !alive && delay.is_none() {
            color(p.colors.health_error)
        } else if selected {
            p.selection_text()
        } else {
            color(p.text_primary)
        };
        let target_group = group.name.clone();
        let target_node = name.to_owned();
        let landing = name.to_owned();
        let chainable = self.client.chain_profile().is_some_and(|profile| {
            node.is_some_and(|node| node.node_type.eq_ignore_ascii_case("socks5"))
                || profile.proxy_chains.contains_key(name)
        });

        let select = match view_mode {
            ProxyViewMode::Grid => col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_start()
                .justify_center()
                .gap(3.0)
                .on_press(move |s: &mut Client| {
                    s.select(target_group.clone(), target_node.clone())
                }),
            ProxyViewMode::List => row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .items_center()
                .gap(8.0)
                .on_press(move |s: &mut Client| {
                    s.select(target_group.clone(), target_node.clone())
                }),
        };
        let mut select = select
            .key(format!("proxy-select-{}-{name}", group.name))
            .role("radio")
            .label(format!("{} {name}", group.name))
            .checked(selected)
            .focusable(true);
        if chainable {
            select = select
                .on_secondary_press(move |s: &mut Client, _, _| s.open_chain(landing.clone()));
        }
        let select = match view_mode {
            ProxyViewMode::Grid => select
                .child(
                    label(
                        name.to_owned(),
                        12.5,
                        if selected { 600.0 } else { 500.0 },
                        ink,
                    )
                    .w_full()
                    .truncate_fade(),
                )
                .child(badge(kind, p.control_bg(), color(p.text_muted))),
            ProxyViewMode::List => select
                .child(
                    label(
                        name.to_owned(),
                        12.5,
                        if selected { 600.0 } else { 500.0 },
                        ink,
                    )
                    .grow(1.0)
                    .truncate_fade(),
                )
                .child(badge(kind, p.control_bg(), color(p.text_muted))),
        };

        let measure_name = name.to_owned();
        let test = press_feel(
            el().key(format!("proxy-delay-{}-{name}", group.name))
                .role("button")
                .label(format!("{} {name}", self.strings.proxies_test_single_tip))
                .focusable(true)
                .h_full()
                .px(8.0)
                .min_w(if matches!(view_mode, ProxyViewMode::Grid) {
                    54.0
                } else {
                    68.0
                })
                .center()
                .radius(7.0)
                .hover_fill(p.control_bg())
                .child(self.node_delay(pending, testing, delay)),
        )
        .on_press(move |s: &mut Client| s.measure(std::slice::from_ref(&measure_name)));

        let body = match view_mode {
            ProxyViewMode::Grid => row()
                .w_full()
                .h_full()
                .items_center()
                .gap(4.0)
                .px(10.0)
                .child(select)
                .child(test),
            ProxyViewMode::List => row()
                .w_full()
                .h_full()
                .items_center()
                .gap(4.0)
                .child(select)
                .child(test),
        };

        let mut tile = match view_mode {
            ProxyViewMode::Grid => col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h(tk::PROXY_CARD_H)
                .radius(10.0)
                .continuous_corners(),
            ProxyViewMode::List => row()
                .w_full()
                .h(PROXY_ROW_H)
                .radius(8.0)
                .continuous_corners(),
        };
        if selected {
            let bar = match view_mode {
                ProxyViewMode::Grid => el()
                    .absolute(0.0, 0.0)
                    .w(30.0)
                    .h(3.0)
                    .radius(1.5)
                    .fill(color(p.accent)),
                ProxyViewMode::List => el()
                    .absolute(0.0, 0.0)
                    .w(3.0)
                    .h_full()
                    .radius(1.5)
                    .fill(color(p.accent)),
            };
            tile = tile.child(bar);
        }
        tile = tile
            .key(format!("proxy-node-{}-{name}", group.name))
            .fill(color(if selected {
                p.selection_bg()
            } else {
                p.surface
            }))
            .border(
                1.0,
                color(if selected {
                    p.accent.over(p.surface, 0.35)
                } else {
                    p.border
                }),
            )
            .hover_fill(if selected {
                color(p.selection_bg())
            } else {
                p.control_hover_bg()
            })
            .press_scale(0.985)
            .press_motion(Curve::tween(0.08, Easing::EASE_OUT), motion::SNAP)
            .child(body);
        tile
    }

    fn node_toolbar(&self, group: &ProxyGroup) -> El {
        let p = self.palette;
        let t = self.strings;
        let prefs = &self.client.preferences;
        let search = self
            .input(
                &self.client.search,
                "node-search",
                t.proxies_search_placeholder,
            )
            .max_w(250.0)
            .on_edit(|s: &mut Client| &mut s.search);
        let hide = row()
            .items_center()
            .gap(6.0)
            .child(label(
                t.proxies_hide_unavailable,
                11.5,
                500.0,
                color(p.text_muted),
            ))
            .child(switch::<Client>(
                "proxy-hide-unavailable",
                prefs.hide_unavailable_proxies,
                t.proxies_hide_unavailable,
                p,
                |s| {
                    s.preferences.hide_unavailable_proxies =
                        !s.preferences.hide_unavailable_proxies;
                    s.save_preferences();
                },
            ));
        let view = segmented::<Client, ProxyViewMode>(
            "proxy-view-segments",
            prefs.proxy_view_mode,
            [
                ("proxy-view-grid", ProxyViewMode::Grid, t.proxies_view_grid),
                ("proxy-view-list", ProxyViewMode::List, t.proxies_view_list),
            ],
            false,
            p,
            |s, mode| {
                s.preferences.proxy_view_mode = mode;
                s.save_preferences();
            },
        );
        let sort = segmented::<Client, ProxySortMode>(
            "proxy-sort-segments",
            prefs.proxy_sort_mode,
            [
                (
                    "proxy-sort-default",
                    ProxySortMode::Default,
                    t.proxies_sort_default,
                ),
                (
                    "proxy-sort-delay",
                    ProxySortMode::DelayAsc,
                    t.proxies_sort_delay,
                ),
                (
                    "proxy-sort-name",
                    ProxySortMode::NameAsc,
                    t.proxies_sort_name,
                ),
            ],
            false,
            p,
            |s, mode| {
                s.preferences.proxy_sort_mode = mode;
                s.save_preferences();
            },
        );
        let testing = self
            .client
            .session
            .delays
            .running
            .contains(group.now.as_str());
        let names = group.all.clone();
        let test = button::<Client>(
            "proxy-test-group",
            Some(&icons::GAUGE),
            if testing {
                t.proxies_testing
            } else {
                t.proxies_test_delay
            },
            tk::CONTROL_H,
            ButtonKind::Primary,
            p,
            move |s| s.measure(&names),
        );
        row()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(10.0)
            .child(
                row()
                    .grow(1.0)
                    .min_w(220.0)
                    .flex_wrap()
                    .items_center()
                    .gap(8.0)
                    .child(search)
                    .child(hide),
            )
            .child(
                row()
                    .flex_wrap()
                    .items_center()
                    .gap(8.0)
                    .child(view)
                    .child(sort)
                    .child(test),
            )
    }

    fn node_panel(
        &self,
        snapshot: &ProxiesSnapshot,
        group: &ProxyGroup,
        width: f32,
        height: f32,
    ) -> El {
        let p = self.palette;
        let prefs = &self.client.preferences;
        let resolver = snapshot.batch_resolver();
        let indices = Arc::new(shared::indices(
            snapshot,
            group,
            self.client.search.text.trim(),
            &resolver,
            prefs,
        ));
        let count = indices.len();
        let view_mode = prefs.proxy_view_mode;
        let columns = match view_mode {
            ProxyViewMode::List => 1,
            ProxyViewMode::Grid if width >= 760.0 => 4,
            ProxyViewMode::Grid if width >= 560.0 => 3,
            ProxyViewMode::Grid if width >= 360.0 => 2,
            ProxyViewMode::Grid => 1,
        };
        let gap = 8.0;
        let row_height = match view_mode {
            ProxyViewMode::Grid => tk::PROXY_CARD_H,
            ProxyViewMode::List => PROXY_ROW_H,
        };
        let rows = count.div_ceil(columns);
        let list_height = (height - 96.0).max(240.0);
        let strings = self.strings;
        let colors = self.colors;
        let group_name = group.name.clone();
        let key_group = group.name.clone();
        let row_group = group.name.clone();
        let keys = indices.clone();
        let list = col()
            .w_full()
            .h(list_height)
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows,
                row_height + gap,
                move |_: &Client, index| format!("proxy-row-{key_group}-{index}").into(),
                move |client: &Client, row_index| {
                    let page = Page {
                        client,
                        strings,
                        palette: p,
                        colors,
                    };
                    let Some(snapshot) = &client.snapshot else {
                        return row();
                    };
                    let Some(group) = snapshot.groups.iter().find(|group| group.name == row_group)
                    else {
                        return row();
                    };
                    let mut line = row().w_full().h(row_height + gap).items_start().gap(gap);
                    let start = row_index * columns;
                    let end = (start + columns).min(keys.len());
                    for position in start..end {
                        let Some(&node_index) = keys.get(position) else {
                            continue;
                        };
                        let Some(name) = group.all.get(node_index) else {
                            continue;
                        };
                        line = line.child(page.node(snapshot, group, name, view_mode));
                    }
                    if matches!(view_mode, ProxyViewMode::Grid) {
                        for _ in end..(start + columns) {
                            line = line.child(el().grow(1.0).shrink());
                        }
                    }
                    line
                },
            );
        let list = col()
            .key(format!("proxy-nodes-scroll-{group_name}"))
            .w_full()
            .h(list_height)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list)
            .transition(Transition::opacity())
            .transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(0.10, Easing::EASE_IN),
            );

        let mut panel = col().w_full().gap(12.0).child(self.node_toolbar(group));
        if let Some(draft) = &self.client.profiles.chain {
            panel = panel.child(self.chain_editor(draft));
        }
        if count == 0 {
            panel = panel.child(card(p).child(ui::empty_state(
                &icons::GLOBE,
                self.strings.proxies_empty,
                self.strings.home_no_proxy_groups,
                None,
                p,
            )));
        } else {
            panel = panel.child(list);
        }
        panel
    }

    pub(super) fn proxies(&self, width: f32, height: f32) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let Some(snapshot) = &s.snapshot else {
            return card(p).child(ui::empty_state(
                &icons::GLOBE,
                t.proxies_empty,
                if s.session.backend.is_none() {
                    t.home_action_connect
                } else if s.error.is_some() {
                    t.home_exit_retry
                } else {
                    t.home_action_connecting
                },
                None,
                p,
            ));
        };
        let prefs = &s.preferences;
        let mut groups: Vec<&ProxyGroup> = shared::ordered_groups(snapshot, prefs);
        groups.retain(|group| group.is_selector());
        groups.sort_by_key(|group| {
            prefs
                .pinned_proxy_groups
                .iter()
                .position(|name| name == &group.name)
                .unwrap_or(usize::MAX)
        });
        if groups.is_empty() {
            return card(p).child(ui::empty_state(
                &icons::GLOBE,
                t.proxies_empty,
                t.home_no_proxy_groups,
                None,
                p,
            ));
        }
        let selected = prefs
            .selected_proxy_group
            .as_deref()
            .and_then(|name| groups.iter().find(|group| group.name == name))
            .or_else(|| {
                shared::primary_group(
                    snapshot,
                    s.config.mode,
                    s.data.rules.catch_all_target(),
                    prefs,
                )
                .and_then(|name| groups.iter().find(|group| group.name == name))
            })
            .copied()
            .unwrap_or(groups[0]);
        let split = width >= 820.0;
        let nodes_width = if split {
            (width - 254.0).max(320.0)
        } else {
            width
        };
        let group_panel = self.group_panel(&groups, &selected.name, split, height);
        let nodes = self.node_panel(snapshot, selected, nodes_width, height);
        let providers = if s.data.proxy_providers.is_empty() {
            el()
        } else {
            card(p)
                .padding(14.0)
                .child(self.providers(ProviderKind::Proxy))
        };
        let main = if split {
            row()
                .w_full()
                .items_start()
                .gap(14.0)
                .child(
                    col()
                        .w(240.0)
                        .shrink()
                        .gap(14.0)
                        .child(group_panel)
                        .child(providers),
                )
                .child(col().grow(1.0).shrink().min_w(0.0).child(nodes))
        } else {
            col()
                .w_full()
                .gap(12.0)
                .child(group_panel)
                .child(nodes)
                .child(providers)
        };
        let mut body = col().w_full().gap(14.0);
        if s.session.capabilities.allow_runtime_config_patch {
            body = body.child(self.modes());
        }
        body.child(main)
    }

    fn chain_editor(&self, draft: &super::profiles::ChainDraft) -> El {
        let p = self.palette;
        let labels = proxy_chain::labels(self.client.preferences.effective_locale());
        let removable = self
            .client
            .chain_profile()
            .is_some_and(|profile| profile.proxy_chains.contains_key(&draft.landing));
        let supported = proxy_chain::validate_engine(self.client.preferences.core_engine);
        let mut editor = col()
            .w_full()
            .gap(8.0)
            .child(self.line(labels.edit, draft.landing.clone()));
        if let Err(error) = supported {
            editor = editor
                .child(label(error.to_string(), 11.5, 400.0, color(p.colors.health_error)).wrap());
        } else {
            let input = self
                .input(&draft.input, "chain-upstream", labels.choose)
                .on_edit(|s: &mut Client| {
                    let draft = s.profiles.chain.as_mut().unwrap();
                    draft.preview = None;
                    &mut draft.input
                });
            editor = editor.child(row().w_full().gap(8.0).items_center().child(input).child(
                self.action("chain-preview".into(), labels.preview, true, |s| {
                    s.preview_chain(false)
                }),
            ));
            let query = draft.input.text.to_lowercase();
            for name in draft
                .candidates
                .iter()
                .filter(|name| name.to_lowercase().contains(&query))
                .take(4)
            {
                editor = editor.child(
                    press_feel(
                        row()
                            .key(format!("chain-choice-{name}"))
                            .h(30.0)
                            .px(8.0)
                            .items_center()
                            .radius(7.0)
                            .hover_fill(p.hover_bg())
                            .role("button")
                            .label(name.clone())
                            .focusable(true)
                            .child(label(name.clone(), 12.0, 500.0, color(p.text_primary))),
                    )
                    .on_press({
                        let name = name.clone();
                        move |s: &mut Client| {
                            if let Some(draft) = &mut s.profiles.chain {
                                draft.input = rune::TextEdit::new(&name);
                            }
                            s.preview_chain(false);
                        }
                    }),
                );
            }
        }
        let mut actions = row().gap(8.0).child(self.action(
            "chain-cancel".into(),
            self.strings.cancel,
            false,
            |s| s.profiles.chain = None,
        ));
        if removable {
            actions = actions.child(self.action(
                "chain-remove".into(),
                labels.remove,
                false,
                |s| s.preview_chain(true),
            ));
            let name = draft.landing.clone();
            let result = rclash_state::delay::chain_delay_label(
                self.client.session.chain_delays.get(&name),
                self.client.preferences.effective_locale(),
            );
            editor = editor.child(label(labels.limit, 11.5, 400.0, color(p.text_muted)).w_full());
            if !self.client.profiles.is_busy()
                && self.client.local.can_activate()
                && !self.client.local.can_edit()
            {
                actions =
                    actions.child(self.action("chain-delay".into(), result, false, move |s| {
                        s.test_chain_delay(name.clone())
                    }));
            }
        }
        if let Some((_, route)) = &draft.preview {
            editor = editor.child(
                label(
                    route.as_ref().map_or_else(
                        || labels.remove.into(),
                        |route| proxy_chain::describe_route(route, &labels),
                    ),
                    12.0,
                    400.0,
                    color(p.text_primary),
                )
                .w_full()
                .wrap(),
            );
            if !self.client.profiles.is_busy() {
                actions =
                    actions.child(self.action("chain-apply".into(), labels.apply, true, |s| {
                        s.apply_chain()
                    }));
            }
        }
        card(p).padding(14.0).child(editor.child(actions))
    }
}
