use super::{
    shell::{color, tk, Page},
    Client,
};
use rclash_backend::proxy_chain;
use rclash_core::{
    config::ProxySortMode,
    formatting::format_delay,
    models::{ProxyGroup, RoutingMode},
};
use rclash_state::proxies as shared;
use rune::{col, el, row, text, El, GrowthSpec, ScrollSpec, TextStyle};
use std::sync::Arc;

// Only the filtered indices and the first row of each section are retained.
// Group headers and cards share one scrolling viewport.
struct Section {
    first_row: usize,
    name: String,
    indices: Vec<usize>,
}

fn section_at(sections: &[Section], row: usize) -> &Section {
    &sections[sections.partition_point(|s| s.first_row <= row) - 1]
}

impl Page<'_> {
    pub(super) fn modes(&self) -> El {
        let p = self.palette;
        let mut modes = row()
            .w_full()
            .gap(tk::GAP_INLINE)
            .padding(tk::TRACK_INSET)
            .radius(tk::RADIUS)
            .fill(color(p.pill_bg()));
        for (mode, label) in [
            (RoutingMode::Rule, self.strings.mode_rule),
            (RoutingMode::Global, self.strings.mode_global),
            (RoutingMode::Direct, self.strings.mode_direct),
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

    fn filters(&self) -> El {
        let prefs = &self.client.preferences;
        let label = match prefs.proxy_sort_mode {
            ProxySortMode::Default => self.strings.proxies_sort_default,
            ProxySortMode::NameAsc => self.strings.proxies_sort_name,
            ProxySortMode::DelayAsc => self.strings.proxies_sort_delay,
        };
        let search = self
            .input(
                &self.client.search,
                "node-search",
                self.strings.proxies_search_placeholder,
            )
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
                self.strings.proxies_hide_unavailable,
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
            ("…".to_owned(), self.colors.route_proxy)
        } else if testing {
            (
                self.strings.proxies_testing.to_owned(),
                self.colors.route_proxy,
            )
        } else if node.is_some_and(|n| !n.alive) && delay.is_none() {
            (
                self.strings.status_error.to_owned(),
                self.colors.health_error,
            )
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
        let chainable = self.client.chain_profile().is_some_and(|profile| {
            node.is_some_and(|node| node.node_type.eq_ignore_ascii_case("socks5"))
                || profile.proxy_chains.contains_key(name)
        });
        let landing = name.to_owned();
        let mut select = row()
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
        if chainable {
            select = select
                .on_secondary_press(move |s: &mut Client, _, _| s.open_chain(landing.clone()));
        }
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
            .label(format!(
                "{} {name} {value}",
                self.strings.proxies_test_single_tip
            ))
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

    pub(super) fn proxies(&self, width: f32) -> El {
        let p = self.palette;
        let mut list = col()
            .key("groups")
            .w_full()
            .grow(1.)
            .shrink()
            .gap(tk::GAP_COMPACT);
        let Some(snapshot) = &self.client.snapshot else {
            return list.center().child(
                text(if self.client.session.backend.is_none() {
                    self.strings.home_action_connect
                } else if self.client.error.is_some() {
                    self.strings.home_exit_retry
                } else {
                    self.strings.home_action_connecting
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
                .child(text(self.strings.proxies_empty).color(color(p.text_muted)));
        }
        let columns = ((width + tk::GAP_COMPACT) / (tk::QUICK_NODE_MIN_W + tk::GAP_COMPACT))
            .floor()
            .max(1.) as usize;
        let tile_width = (width + tk::GAP_COMPACT) / columns as f32 - tk::GAP_COMPACT;
        list = list.child(self.filters());
        if let Some(draft) = &self.client.profiles.chain {
            list = list.child(self.chain_editor(draft, snapshot));
        }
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
        let mut sections = Vec::new();
        let mut count = 0;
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
            let rows = indices.len().div_ceil(columns);
            sections.push(Section {
                first_row: count,
                name: group.name.clone(),
                indices,
            });
            count += 1 + rows;
        }
        if sections.is_empty() {
            return list.child(text(self.strings.proxies_empty).color(color(p.text_muted)));
        }

        let sections = Arc::new(sections);
        let keys = sections.clone();
        let strings = self.strings;
        let colors = self.colors;
        let height = tk::PROXY_CARD_H + tk::GAP_COMPACT;
        let rows = col()
            .key("proxy-rows")
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                height,
                move |_: &Client, i| {
                    let section = section_at(&keys, i);
                    format!("{}-{}", section.name, i - section.first_row).into()
                },
                move |client: &Client, i| {
                    let section = section_at(&sections, i);
                    let Some(snapshot) = &client.snapshot else {
                        return el();
                    };
                    let Some(group) = snapshot.groups.iter().find(|g| g.name == section.name)
                    else {
                        return el();
                    };
                    let page = Page {
                        client,
                        strings,
                        palette: p,
                        colors,
                    };
                    let mut line = row().w_full().h(height).center_y().gap(tk::GAP_COMPACT);
                    if i == section.first_row {
                        return line.child(page.group_heading(group, section.indices.len()));
                    }
                    let start = (i - section.first_row - 1) * columns;
                    for &index in section.indices[start..].iter().take(columns) {
                        if let Some(name) = group.all.get(index) {
                            line = line.child(page.node(snapshot, group, name, tile_width));
                        }
                    }
                    line
                },
            );
        list.child(
            col()
                .key("proxy-scroll")
                .w_full()
                .grow(1.)
                .shrink()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(rows),
        )
    }

    fn chain_editor(
        &self,
        draft: &super::profiles::ChainDraft,
        snapshot: &rclash_core::models::ProxiesSnapshot,
    ) -> El {
        let labels = proxy_chain::labels(self.client.preferences.effective_locale());
        let removable = self
            .client
            .chain_profile()
            .is_some_and(|p| p.proxy_chains.contains_key(&draft.landing));
        let supported = proxy_chain::validate_engine(self.client.preferences.core_engine);
        let mut editor = col()
            .w_full()
            .gap(tk::GAP_INLINE)
            .child(self.line(labels.edit, draft.landing.clone()));
        if let Err(err) = supported {
            editor = editor.child(text(err.to_string()).color(color(self.colors.health_error)));
        } else {
            let input = self
                .input(&draft.input, "chain-upstream", labels.choose)
                .on_edit(|s: &mut Client| {
                    let draft = s.profiles.chain.as_mut().unwrap();
                    draft.preview = None;
                    &mut draft.input
                });
            editor = editor.child(row().gap(tk::GAP_INLINE).child(input).child(self.action(
                "chain-preview".into(),
                labels.preview,
                true,
                |s| s.preview_chain(false),
            )));
            let query = draft.input.text.to_lowercase();
            for name in proxy_chain::upstream_candidates(snapshot, &draft.landing)
                .into_iter()
                .filter(|name| name.to_lowercase().contains(&query))
                .take(4)
            {
                editor = editor.child(
                    row()
                        .key(format!("chain-choice-{name}"))
                        .h(tk::CONTROL_H)
                        .px(tk::CONTROL_PX)
                        .center_y()
                        .radius(tk::RADIUS)
                        .hover_border(color(self.palette.accent))
                        .role("button")
                        .label(name.clone())
                        .focusable(true)
                        .press_on_return()
                        .on_press({
                            let name = name.clone();
                            move |s: &mut Client| {
                                if let Some(draft) = &mut s.profiles.chain {
                                    draft.input = rune::TextEdit::new(&name);
                                }
                                s.preview_chain(false);
                            }
                        })
                        .child(text(name).color(color(self.palette.text_primary))),
                );
            }
        }
        let mut actions = row().gap(tk::GAP_INLINE).child(self.action(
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
            editor = editor.child(
                text(labels.limit)
                    .w_full()
                    .color(color(self.palette.text_muted)),
            );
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
                text(route.as_ref().map_or_else(
                    || labels.remove.into(),
                    |route| proxy_chain::describe_route(route, &labels),
                ))
                .w_full()
                .color(color(self.palette.text_primary)),
            );
            if !self.client.profiles.is_busy() {
                actions =
                    actions.child(self.action("chain-apply".into(), labels.apply, true, |s| {
                        s.apply_chain()
                    }));
            }
        }
        editor.child(actions)
    }

    fn group_heading(&self, group: &ProxyGroup, count: usize) -> El {
        let p = self.palette;
        let prefs = &self.client.preferences;
        let pinned = prefs.pinned_proxy_groups.contains(&group.name);
        let pin_target = group.name.clone();
        let test_target = group.name.clone();
        let heading = row()
            .center_y()
            .gap(tk::GAP_COMPACT)
            .child(
                text(group.name.clone())
                    .shrink()
                    .truncate_fade()
                    .font(TextStyle::new(tk::TEXT_SECTION, 600.))
                    .color(color(p.text_primary)),
            )
            .child(
                text(count.to_string())
                    .font(TextStyle::new(tk::TEXT_BODY, 500.).mono())
                    .color(color(p.text_muted)),
            );
        heading
            .w_full()
            .child(el().grow(1.))
            .child(self.action(
                format!("pin-{}", group.name),
                if pinned {
                    self.strings.proxies_unpin
                } else {
                    self.strings.proxies_pin
                },
                pinned,
                move |s| {
                    shared::toggle_pin(&mut s.preferences, pin_target.clone());
                    s.save_preferences();
                },
            ))
            .child(self.action(
                format!("measure-{}", group.name),
                self.strings.proxies_test_delay,
                false,
                move |s| {
                    let Some(group) = s
                        .snapshot
                        .as_ref()
                        .and_then(|snap| snap.groups.iter().find(|g| g.name == test_target))
                    else {
                        return;
                    };
                    let names = group.all.clone();
                    s.measure(&names);
                },
            ))
    }
}
