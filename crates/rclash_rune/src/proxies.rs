use super::{
    shell::{color, tk, Page},
    Client,
};
use crate::{
    icons,
    ui::{
        self, badge, button, card, label, loading_button, mono_label, motion, press_feel,
        segmented, ButtonKind,
    },
};
use rclash_backend::proxy_chain;
use rclash_core::{
    config::{ProxySortMode, ProxyViewMode},
    formatting::format_delay,
    models::{ProxiesSnapshot, ProxyGroup},
};
use rclash_state::proxies as shared;
use rune::{col, el, row, Color, Curve, Easing, El, GrowthSpec, ScrollSpec};

#[cfg(any(target_os = "android", target_os = "ios"))]
#[derive(Default)]
pub(super) enum OfflineProxies {
    #[default]
    Idle,
    Loading,
    Failed,
    Ready(ProxiesSnapshot),
}

impl Client {
    fn proxy_page_snapshot(&self) -> Option<&ProxiesSnapshot> {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let OfflineProxies::Ready(snapshot) = &self.data.offline_proxies {
            if self.session.backend.is_none() {
                return Some(snapshot);
            }
        }
        self.snapshot.as_ref()
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub(super) fn load_offline_proxies(&mut self) {
        if self.profiles.index.active_profile_or_first().is_none() {
            return;
        }
        self.data.offline_proxies = OfflineProxies::Loading;
        let revision = self.page_revision;
        let index = self.profiles.index.clone();
        let auto_url = self
            .preferences
            .auto_best_node
            .then(|| self.preferences.delay_test_url.clone());
        let store = rclash_backend::ProfileStore::new(self.profiles.paths());
        let app = self.app.clone();
        self.page_tasks.spawn_on(
            async move {
                // Aborting the page task cannot cancel an already running blocking parse.
                static PARSER: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
                let Ok(permit) = PARSER.acquire().await else {
                    return;
                };
                let result = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    rclash_backend::OverridePipeline::new(store)
                        .offline_proxies(&index, auto_url.as_deref())
                })
                .await;
                app.update_if(move |s, _| {
                    if s.page_revision != revision || s.session.backend.is_some() {
                        return false;
                    }
                    s.data.offline_proxies = match result {
                        Ok(Ok(mut snapshot)) => {
                            for group in &mut snapshot.groups {
                                if let Some(saved) = s.preferences.selected_proxies.get(&group.name)
                                {
                                    if group.all.iter().any(|name| name.as_str() == saved.as_str())
                                    {
                                        group.now.clone_from(saved);
                                    }
                                }
                            }
                            OfflineProxies::Ready(snapshot)
                        }
                        _ => OfflineProxies::Failed,
                    };
                    true
                });
            },
            &self.runtime,
        );
    }

    fn select_proxy_node(&mut self, group: String, name: String) {
        if self.snapshot.is_some() {
            self.select(group, name);
            return;
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            let OfflineProxies::Ready(snapshot) = &mut self.data.offline_proxies else {
                return;
            };
            if self.session.backend.is_some() || self.local.session.busy() {
                return;
            }
            let Some(target) = snapshot.groups.iter_mut().find(|g| g.name == group) else {
                return;
            };
            if target.now == name || !target.all.iter().any(|n| n.as_str() == name.as_str()) {
                return;
            }
            // Both VPN hosts read the selection from disk, even on an immediate start.
            let mut next = self.preferences.clone();
            next.selected_proxies.insert(group, name.clone());
            if self.prefs_writer.save_now(&next).is_err() {
                self.data.error = Some(
                    if self.preferences.effective_locale()
                        == rclash_core::config::SupportedLocale::ZhCn
                    {
                        "无法保存节点选择，请重试。"
                    } else {
                        "Could not save the node selection. Try again."
                    }
                    .into(),
                );
                return;
            }
            self.preferences = next;
            self.data.error = None;
            target.now = name;
        }
    }
}

impl Page<'_> {
    pub(super) fn delay_hint(&self, leaf: &str, delay: Option<u32>, action: &str) -> String {
        use rclash_state::delay::DelayFailure;
        let tests = &self.client.session.delays;
        let Some(failure) = tests
            .failure(leaf)
            .filter(|_| delay.is_none() && !tests.running.contains(leaf))
        else {
            return action.to_owned();
        };
        let zh = self.client.preferences.effective_locale()
            == rclash_core::config::SupportedLocale::ZhCn;
        let reason = match (failure, zh) {
            (DelayFailure::Http(504), true) => "测速超时 (HTTP 504)",
            (DelayFailure::Http(504), false) => "Delay test timed out (HTTP 504)",
            (DelayFailure::Http(503), true) => "内核测速失败 (HTTP 503)",
            (DelayFailure::Http(503), false) => "Core delay test failed (HTTP 503)",
            (DelayFailure::Http(status), _) => return format!("HTTP {status} · {action}"),
            (DelayFailure::Transport, true) => "控制器连接失败",
            (DelayFailure::Transport, false) => "Controller connection failed",
            (DelayFailure::InvalidResponse, true) => "未返回有效延迟",
            (DelayFailure::InvalidResponse, false) => "No valid delay returned",
        };
        format!("{reason} · {action}")
    }

    fn group_tab(
        &self,
        resolver: &rclash_core::models::ProxyResolver<'_>,
        group: &ProxyGroup,
        active: bool,
    ) -> El {
        let p = self.palette;
        let resolved = resolver.resolve(&group.name);
        let chain = resolved.chain();
        let now_label = if group.is_auto_node(&group.now) {
            if chain.len() > 2 {
                format!("{} › {}", self.strings.auto_best_node, resolved.leaf())
            } else {
                self.strings.auto_best_node.to_owned()
            }
        } else if chain.len() > 2 {
            format!("{} › {}", chain[1], resolved.leaf())
        } else {
            group.now.clone()
        };
        let delay = resolved.delay.or(group.delay);
        let testing = chain
            .iter()
            .any(|name| self.client.session.delays.running.contains(*name));
        let testable =
            self.client.snapshot.is_some() && rclash_state::delay::is_testable(&group.now);
        let group_name = group.name.clone();
        let test_target = group.name.clone();
        let selected_ink = if active {
            p.selection_text()
        } else {
            color(p.text_primary)
        };
        let icon_ink = if active {
            color(p.accent)
        } else {
            color(p.text_muted)
        };
        let mut delay_el = self.node_delay(
            format!("proxies-grp-{}", group.name),
            resolved.leaf(),
            false,
            testing,
            delay,
            p.sizes.text_small,
        );
        if testable {
            delay_el = press_feel(
                row()
                    .key(format!("proxy-group-test-{}", group.name))
                    .role("button")
                    .label(format!(
                        "{} {}",
                        self.strings.proxies_test_delay, group.name
                    ))
                    .help(self.delay_hint(
                        resolved.leaf(),
                        delay,
                        self.strings.proxies_test_active_node_tip,
                    ))
                    .focusable(true)
                    .min_w(40.0)
                    .px(5.0)
                    .py(2.0)
                    .radius(p.sizes.radius_inner)
                    .continuous_corners()
                    .items_center()
                    .justify_end()
                    .hover_fill(p.control_hover_bg())
                    .child(delay_el),
            )
            .on_press(move |s: &mut Client| {
                s.measure(std::slice::from_ref(&test_target));
            });
        }
        let mut item = row()
            .key(format!("proxy-group-select-{}", group.name))
            .transition(rune::Transition::none())
            .role("tab")
            .label(group.name.clone())
            .help(format!("{} · {now_label}", group.group_type))
            .checked(active)
            .focusable(true)
            .w_full()
            .h(52.0)
            .px(10.0)
            .py(8.0)
            .gap(8.0)
            .items_center()
            .justify_between()
            .radius(p.sizes.radius)
            .continuous_corners()
            .hover_fill(if active {
                Color::TRANSPARENT
            } else {
                p.hover_bg()
            });
        if active {
            item = item.child(
                el().key("proxy-group-active-pill")
                    .transition(rune::Transition::none())
                    .matched("proxy-group-thumb")
                    .matched_in_place()
                    .matched_motion(motion::slide())
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(p.sizes.radius)
                    .continuous_corners()
                    .fill(color(p.selection_bg())),
            );
        }
        item.child(
            col()
                .flex_basis(0.0)
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(ui::node_label(
                    &group.name,
                    p.sizes.text_label,
                    if active { 600.0 } else { 400.0 },
                    selected_ink,
                    icon_ink,
                ))
                .child(ui::node_label(
                    &now_label,
                    p.sizes.text_small,
                    400.0,
                    color(p.text_muted),
                    color(p.text_muted),
                )),
        )
        .child(delay_el)
        .on_press(move |s: &mut Client| {
            s.preferences.selected_proxy_group = Some(group_name.clone());
            s.save_preferences();
        })
    }

    fn group_chip(
        &self,
        resolver: &rclash_core::models::ProxyResolver<'_>,
        group: &ProxyGroup,
        active: bool,
    ) -> El {
        let p = self.palette;
        let name = group.name.clone();
        let resolved = resolver.resolve(&group.name);
        let delay = resolved.delay.or(group.delay);
        let testing = resolved
            .chain()
            .iter()
            .any(|item| self.client.session.delays.running.contains(*item));
        press_feel(
            row()
                .key(format!("proxy-group-chip-{}", group.name))
                .transition(rune::Transition::none())
                .role("tab")
                .label(group.name.clone())
                .help(format!(
                    "{} · {}",
                    group.group_type,
                    if group.is_auto_node(&group.now) {
                        self.strings.auto_best_node
                    } else {
                        &group.now
                    }
                ))
                .checked(active)
                .focusable(true)
                .h(32.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .radius(p.sizes.radius)
                .continuous_corners()
                .border(
                    1.0,
                    color(if active {
                        p.accent.over(p.surface, 0.35)
                    } else {
                        p.border
                    }),
                )
                .fill(color(if active { p.selection_bg() } else { p.surface }))
                .hover_fill(if active {
                    color(p.selection_bg())
                } else {
                    p.control_hover_bg()
                })
                .child(ui::node_label(
                    &group.name,
                    p.sizes.text_body,
                    if active { 600.0 } else { 400.0 },
                    if active {
                        p.selection_text()
                    } else {
                        color(p.text_primary)
                    },
                    if active {
                        color(p.accent)
                    } else {
                        color(p.text_muted)
                    },
                ))
                .child(self.node_delay(
                    format!("proxies-grp-narrow-{}", group.name),
                    resolved.leaf(),
                    false,
                    testing,
                    delay,
                    p.sizes.text_small,
                )),
        )
        .on_press(move |s: &mut Client| {
            s.preferences.selected_proxy_group = Some(name.clone());
            s.save_preferences();
        })
    }

    fn group_panel(
        &self,
        resolver: &rclash_core::models::ProxyResolver<'_>,
        groups: &[&ProxyGroup],
        active_name: &str,
        split: bool,
        height: f32,
    ) -> El {
        let p = self.palette;
        if split {
            let mut list = col().w_full().gap(4.0);
            for group in groups {
                list = list.child(self.group_tab(resolver, group, group.name == active_name));
            }
            card(p).w_full().padding(6.0).child(list)
        } else {
            let mut chips = row().w_full().flex_wrap().gap(6.0);
            for group in groups {
                chips = chips.child(self.group_chip(resolver, group, group.name == active_name));
            }
            col()
                .key("proxy-groups-scroll")
                .w_full()
                .max_h((height * 0.25).max(80.0))
                .shrink()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(chips)
        }
    }

    fn node_delay(
        &self,
        key: String,
        leaf: &str,
        pending: bool,
        testing: bool,
        delay: Option<u32>,
        size: f32,
    ) -> El {
        let p = self.palette;
        if pending || testing {
            return ui::pulsing_bar(
                format!("{key}-pulse"),
                32.0,
                10.0,
                ui::alpha(p.accent, 0.42),
                self.client.reduce_motion(),
            );
        }
        if delay.is_none() {
            if let Some(reason) = self.client.session.delays.failure(leaf) {
                use rclash_state::delay::DelayFailure;
                let text = match reason {
                    DelayFailure::Http(code) => format!("HTTP {code}"),
                    DelayFailure::Transport | DelayFailure::InvalidResponse => {
                        self.strings.home_probe_failed.to_owned()
                    }
                };
                return mono_label(text, size, 500., p.destructive_text());
            }
        }
        mono_label(format_delay(delay), size, 500.0, p.delay_color(delay))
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
        let grid = matches!(view_mode, ProxyViewMode::Grid);
        let selected = group.now == name;
        let pending = self.client.session.selections.pending(&group.name) == Some(name);
        let testing = self.client.session.delays.running.contains(name);
        let resolved = snapshot.resolve_proxy(name);
        let delay = resolved.delay;
        let auto = group.is_auto_node(name);
        let auto_title;
        let title = if auto {
            auto_title = format!("♻ {}", self.strings.auto_best_node);
            auto_title.as_str()
        } else {
            name
        };
        let kind = if auto && resolved.leaf() != name {
            resolved.leaf()
        } else {
            node.map_or("Proxy", |node| node.node_type.as_str())
        };
        let udp = if node.is_some_and(|node| node.udp) {
            " · UDP"
        } else {
            ""
        };
        let alive = node.is_none_or(|node| node.alive);
        let ink = if !alive && delay.is_none() {
            color(p.colors.health_error)
        } else if selected {
            p.selection_text()
        } else {
            color(p.text_primary)
        };
        let icon_ink = if selected {
            color(p.accent)
        } else {
            color(p.text_muted)
        };
        let target_group = group.name.clone();
        let target_node = name.to_owned();
        let landing = name.to_owned();
        let upstream = self
            .client
            .chain_profile()
            .and_then(|profile| profile.proxy_chains.get(name));
        let chainable = !auto && self.client.chain_profile().is_some();

        let measure_name = name.to_owned();
        let delay_val = self.node_delay(
            format!("proxy-delay-{}-{name}", group.name),
            resolved.leaf(),
            pending,
            testing,
            delay,
            p.sizes.text_small,
        );
        let delay_control =
            if self.client.snapshot.is_some() && rclash_state::delay::is_testable(name) {
                press_feel(
                    row()
                        .key(format!("proxy-delay-{}-{name}", group.name))
                        .role("button")
                        .label(format!("{} {name}", self.strings.proxies_test_single_tip))
                        .help(self.delay_hint(
                            resolved.leaf(),
                            delay,
                            self.strings.proxies_test_single_tip,
                        ))
                        .focusable(true)
                        .min_w(if grid { 42.0 } else { 56.0 })
                        .px(6.0)
                        .py(2.0)
                        .radius(p.sizes.radius_inner)
                        .continuous_corners()
                        .items_center()
                        .justify_end()
                        .hover_fill(p.control_hover_bg())
                        .child(delay_val),
                )
                .on_press(move |s: &mut Client| s.measure(std::slice::from_ref(&measure_name)))
            } else {
                delay_val
            };

        let name_label = ui::node_label(
            title,
            p.sizes.text_label,
            if !selected {
                400.0
            } else if grid {
                600.0
            } else {
                500.0
            },
            ink,
            icon_ink,
        );
        let kind_badge = if auto {
            label(kind, p.sizes.text_small, 400., color(p.text_muted))
                .min_w(0.)
                .shrink()
        } else if upstream.is_some() {
            badge(
                p,
                format!("↗ {kind}"),
                color(p.selection_bg()),
                p.selection_text(),
            )
        } else {
            badge(p, kind, p.control_bg(), color(p.text_muted))
        };

        let body = if grid {
            col()
                .flex_basis(0.0)
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .px(10.0)
                .py(7.0)
                .justify_between()
                .child(name_label.w_full())
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(tk::GAP_INLINE)
                        .child(kind_badge)
                        .child(delay_control),
                )
        } else {
            row()
                .flex_basis(0.0)
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .px(tk::CONTROL_PX)
                .items_center()
                .justify_between()
                .gap(10.0)
                .child(name_label.flex_basis(0.0).grow(1.0).min_w(0.0))
                .child(
                    row()
                        .items_center()
                        .gap(tk::GAP_COMPACT)
                        .child(kind_badge)
                        .child(delay_control),
                )
        };

        let mut tile = row()
            .key(format!("proxy-node-{}-{name}", group.name))
            .transition(rune::Transition::none())
            .role("radio")
            .label(format!("{} {title}", group.name))
            .help(upstream.map_or_else(
                || format!("{kind}{udp} · {}", self.strings.proxies_click_select_tip),
                |via| format!("{via} → {name}"),
            ))
            .checked(selected)
            .focusable(true)
            .h(if grid {
                tk::PROXY_CARD_H
            } else {
                tk::PROXY_ROW_H.max(p.sizes.control_h)
            })
            .radius(if grid {
                p.sizes.radius_card
            } else {
                p.sizes.radius
            })
            .continuous_corners()
            .items_center()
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
            .border_layout()
            .hover_fill(if selected {
                color(p.selection_bg())
            } else {
                p.control_hover_bg()
            })
            .press_scale(0.985)
            .press_motion(Curve::tween(0.08, Easing::EASE_OUT), motion::SNAP)
            .on_press(move |s: &mut Client| {
                s.select_proxy_node(target_group.clone(), target_node.clone())
            });
        if grid {
            tile = tile.flex_basis(0.0).grow(1.0).min_w(0.0);
        } else {
            tile = tile.w_full();
        }
        if chainable {
            tile =
                tile.on_secondary_press(move |s: &mut Client, _, _| s.open_chain(landing.clone()));
        }
        if selected {
            tile = tile.child(ui::selection_bar(if grid { 30.0 } else { 18.0 }, p));
        }
        tile.child(body)
    }

    fn node_toolbar(&self, group: &ProxyGroup, width: f32) -> El {
        let compact = width < tk::NARROW_PAGE_W;
        let p = self.palette;
        let t = self.strings;
        let prefs = &self.client.preferences;
        let search = self
            .input(
                &self.client.search,
                "node-search",
                t.proxies_search_placeholder,
            )
            .min_w(if compact { 0. } else { 150. })
            .max_w(240.0)
            .on_edit(|s: &mut Client| &mut s.search);
        let hide_active = prefs.hide_unavailable_proxies;
        let hide = press_feel(
            row()
                .key("proxy-hide-unavailable")
                .role("button")
                .label(t.proxies_hide_unavailable)
                .help(t.proxies_hide_unavailable_tip)
                .checked(hide_active)
                .focusable(true)
                .h(p.sizes.control_h)
                .px(tk::CONTROL_PX)
                .radius(p.sizes.radius)
                .continuous_corners()
                .items_center()
                .fill(if hide_active {
                    color(p.selection_bg())
                } else {
                    p.control_bg()
                })
                .hover_fill(p.control_hover_bg())
                .child(label(
                    t.proxies_hide_unavailable,
                    p.sizes.text_body,
                    500.0,
                    if hide_active {
                        p.selection_text()
                    } else {
                        color(p.text_primary)
                    },
                )),
        )
        .on_press(|s: &mut Client| {
            s.preferences.hide_unavailable_proxies = !s.preferences.hide_unavailable_proxies;
            s.save_preferences();
        });
        let view = segmented::<Client, ProxyViewMode>(
            "proxy-view-segments",
            prefs.proxy_view_mode,
            [
                ("proxy-view-grid", ProxyViewMode::Grid, t.proxies_view_grid),
                ("proxy-view-list", ProxyViewMode::List, t.proxies_view_list),
            ],
            compact,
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
            compact,
            p,
            |s, mode| {
                s.preferences.proxy_sort_mode = mode;
                s.save_preferences();
            },
        );
        let test = if self.client.snapshot.is_none() {
            if let Some(error) = &self.client.data.error {
                label(
                    error.clone(),
                    p.sizes.text_small,
                    400.,
                    p.destructive_text(),
                )
                .wrap()
            } else {
                label(
                    if self.client.preferences.effective_locale()
                        == rclash_core::config::SupportedLocale::ZhCn
                    {
                        "离线预选，连接后可测速并加载动态节点"
                    } else {
                        "Preselect offline. Connect for latency tests and provider nodes."
                    },
                    p.sizes.text_small,
                    400.,
                    color(p.text_muted),
                )
                .wrap()
            }
        } else {
            let names = group.all.clone();
            let running = &self.client.session.delays.running;
            let testing =
                !running.is_empty() && names.iter().any(|name| running.contains(name.as_str()));
            loading_button::<Client>(
                "proxy-test-group",
                &icons::GAUGE,
                &icons::LOADER,
                if testing {
                    t.proxies_testing
                } else {
                    t.proxies_test_delay
                },
                p.sizes.control_h,
                ButtonKind::Primary,
                testing,
                p,
                move |s| s.measure(&names),
            )
            .help(t.proxies_test_group_tip)
        };
        if compact {
            return col()
                .w_full()
                .gap(tk::GAP_COMPACT)
                .child(
                    row()
                        .w_full()
                        .gap(tk::GAP_COMPACT)
                        .child(search.flex_basis(0.).grow(1.))
                        .child(hide),
                )
                .child(
                    row()
                        .w_full()
                        .gap(tk::GAP_COMPACT)
                        .child(view.flex_basis(0.).grow(2.).min_w(0.))
                        .child(sort.flex_basis(0.).grow(3.).min_w(0.)),
                )
                .child(test.w_full().center());
        }
        row()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(tk::GAP_TOOLBAR)
            .child(
                row()
                    .grow(1.0)
                    .min_w(180.0)
                    .flex_wrap()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(search)
                    .child(hide),
            )
            .child(
                row()
                    .flex_wrap()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(view)
                    .child(sort)
                    .child(test),
            )
    }

    fn node_panel(
        &self,
        snapshot: &ProxiesSnapshot,
        resolver: &rclash_core::models::ProxyResolver<'_>,
        group: &ProxyGroup,
        width: f32,
    ) -> El {
        let p = self.palette;
        let prefs = &self.client.preferences;
        let indices = shared::indices(
            snapshot,
            group,
            self.client.search.text.trim(),
            resolver,
            prefs,
        );
        let count = indices.count();
        let view_mode = prefs.proxy_view_mode;
        let grid = matches!(view_mode, ProxyViewMode::Grid);
        let columns = if !grid {
            1
        } else if width < tk::NARROW_PAGE_W {
            1
        } else if width >= 860.0 {
            4
        } else if width >= 580.0 {
            3
        } else if width >= 400.0 {
            2
        } else {
            1
        };
        let gap = if grid {
            tk::GAP_COMPACT
        } else {
            tk::GAP_INLINE
        };
        let row_height = if grid {
            tk::PROXY_CARD_H
        } else {
            tk::PROXY_ROW_H.max(p.sizes.control_h)
        };
        let rows = count.div_ceil(columns);
        let strings = self.strings;
        let colors = self.colors;
        let group_name = &group.name;
        let group_hash = crate::ui::group_key_hash(&group.name);
        let row_group = group.name.clone();
        let list = col()
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows_key_with(
                rows,
                row_height + gap,
                move |_: &Client, index, emit| {
                    crate::ui::emit_group_row_key(b'p', group_hash, columns, index, emit)
                },
                move |client: &Client, row_index| {
                    let page = Page {
                        client,
                        strings,
                        palette: p,
                        colors,
                    };
                    let Some(snapshot) = client.proxy_page_snapshot() else {
                        return row();
                    };
                    let Some(group) = snapshot.groups.iter().find(|group| group.name == row_group)
                    else {
                        return row();
                    };
                    let mut line = row()
                        .w_full()
                        .h(row_height + gap)
                        .pb(gap)
                        .items_start()
                        .gap(gap);
                    let start = row_index * columns;
                    let end = (start + columns).min(count);
                    for position in start..end {
                        let node_index = indices.source(position);
                        let Some(name) = group.all.get(node_index) else {
                            continue;
                        };
                        line = line.child(page.node(snapshot, group, name, view_mode));
                    }
                    if grid {
                        for _ in end..(start + columns) {
                            line = line.child(el().flex_basis(0.0).grow(1.0).shrink());
                        }
                    }
                    line
                },
            )
            .virtual_overscan(0.5, 0.25);
        let list = col()
            .key(format!(
                "proxy-nodes-scroll-{group_name}-{view_mode:?}-{:?}",
                prefs.proxy_sort_mode
            ))
            .w_full()
            .flex_basis(0.0)
            .grow(1.0)
            .min_h(0.0)
            .shrink()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list);

        let mut panel = col()
            .w_full()
            .flex_basis(0.0)
            .grow(1.0)
            .min_h(0.0)
            .gap(tk::GAP_TOOLBAR)
            .child(self.node_toolbar(group, width));
        if let Some(draft) = &self.client.profiles.chain {
            panel = panel.child(self.chain_editor(draft));
        }
        if self.client.chain_manager_open {
            panel = panel.child(self.chain_manager_panel());
        }
        let list = if count == 0 {
            card(p)
                .key(format!("proxies-empty-{}", group.name))
                .flex_basis(0.0)
                .grow(1.0)
                .center()
                .child(ui::empty_state(
                    &icons::GLOBE,
                    self.strings.proxies_empty,
                    self.strings.home_no_proxy_groups,
                    None,
                    p,
                ))
        } else {
            list
        };
        panel.child(ui::tab_body(list))
    }

    pub(super) fn proxies(&self, width: f32, height: f32) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let zh = s.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
        let Some(snapshot) = s.proxy_page_snapshot() else {
            #[cfg(any(target_os = "android", target_os = "ios"))]
            match s.data.offline_proxies {
                OfflineProxies::Loading => {
                    return card(p).child(label(
                        t.proxies_refreshing,
                        p.sizes.text_body,
                        400.,
                        color(p.text_muted),
                    ))
                }
                OfflineProxies::Failed => {
                    return card(p).child(ui::empty_state(
                        &icons::GLOBE,
                        t.proxies_empty,
                        if zh {
                            "请检查当前配置及覆写"
                        } else {
                            "Check the active profile and its overrides"
                        },
                        None,
                        p,
                    ))
                }
                _ => (),
            }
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
                if s.snapshot.is_some() {
                    t.home_no_proxy_groups
                } else if zh {
                    "当前配置没有静态节点，连接后可加载动态节点"
                } else {
                    "No static nodes in this profile. Connect to load provider nodes."
                },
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
        let split = width >= tk::PROXIES_SPLIT_BREAKPOINT;
        let nodes_width = if split {
            (width - tk::PROXIES_GROUP_COL_W - tk::GAP_CARD).max(320.0)
        } else {
            width
        };
        let resolver = snapshot.batch_resolver();
        let group_panel = self.group_panel(&resolver, &groups, &selected.name, split, height);
        let nodes = self.node_panel(snapshot, &resolver, selected, nodes_width);
        let providers =
            (!p.sizes.mobile && width >= tk::NARROW_PAGE_W && !s.data.proxy_providers.is_empty())
                .then(|| self.proxy_providers());
        if split {
            row()
                .w_full()
                .flex_basis(0.0)
                .grow(1.0)
                .min_h(0.0)
                .items_stretch()
                .gap(tk::GAP_CARD)
                .child(
                    col()
                        .key("proxies-left-col")
                        .w(tk::PROXIES_GROUP_COL_W)
                        .h_full()
                        .min_h(0.0)
                        .shrink()
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .gap(tk::GAP_CARD)
                        .child(group_panel)
                        .children(providers),
                )
                .child(
                    col()
                        .flex_basis(0.0)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .min_h(0.0)
                        .child(nodes),
                )
        } else {
            col()
                .w_full()
                .flex_basis(0.0)
                .grow(1.0)
                .min_h(0.0)
                .gap(tk::GAP_TOOLBAR)
                .child(group_panel)
                .child(nodes)
                .children(providers.map(|panel| {
                    col()
                        .key("proxy-providers-scroll")
                        .w_full()
                        .max_h((height * 0.4).max(120.0))
                        .shrink()
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(panel)
                }))
        }
    }

    pub(super) fn chain_header_action(&self) -> El {
        let zh = self.client.preferences.effective_locale()
            == rclash_core::config::SupportedLocale::ZhCn;
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.client.session.backend.is_none() {
            let p = self.palette;
            return badge(
                p,
                if zh { "离线" } else { "Offline" },
                p.control_bg(),
                color(p.text_muted),
            );
        }
        let title = if zh { "链式代理" } else { "Proxy chains" };
        button::<Client>(
            "proxy-chains",
            None,
            title,
            self.palette.sizes.control_h,
            if self.client.chain_manager_open {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            },
            self.palette,
            Client::toggle_chain_manager,
        )
    }

    fn chain_manager_panel(&self) -> El {
        let p = self.palette;
        let s = self.client;
        let zh = s.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
        let labels = proxy_chain::labels(s.preferences.effective_locale());
        let title = if zh { "链式代理" } else { "Proxy chains" };
        let mut body = col().w_full().gap(8.0).child(
            row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(8.0)
                .child(label(
                    title,
                    p.sizes.text_label,
                    600.0,
                    color(p.text_primary),
                ))
                .child(self.action(
                    "chain-manager-close".into(),
                    self.strings.cancel,
                    false,
                    Client::close_chain_manager,
                )),
        );
        if let Some(reason) = s.chain_block_reason(true) {
            body = body.child(
                label(reason, p.sizes.text_small, 400.0, color(p.text_muted))
                    .w_full()
                    .wrap(),
            );
            return card(p)
                .key("chain-manager-panel")
                .transition(ui::content_fade_transition())
                .transition_motion(motion::content_enter(), Curve::Instant)
                .padding(14.0)
                .child(body);
        }
        let help = if zh {
            "前置出口支持静态 SOCKS5 或静态 select 组。选择落地节点设置链路。"
        } else {
            "Choose a destination. Use a static SOCKS5 node or static select group upstream."
        };
        body = body.child(
            label(help, p.sizes.text_small, 400.0, color(p.text_muted))
                .w_full()
                .wrap(),
        );
        if let Some(profile) = s.chain_profile() {
            for (landing, upstream) in &profile.proxy_chains {
                let target = landing.clone();
                body = body.child(
                    row()
                        .key(format!("saved-chain-{landing}"))
                        .transition(rune::Transition::none())
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(8.0)
                        .child(
                            label(
                                format!("{upstream} → {landing}"),
                                p.sizes.text_body,
                                500.0,
                                color(p.text_primary),
                            )
                            .flex_basis(0.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade(),
                        )
                        .child(self.action(
                            format!("saved-chain-edit-{landing}"),
                            labels.edit,
                            false,
                            move |s| s.open_chain(target.clone()),
                        )),
                );
            }
        }
        if s.chain_manager_candidates.is_empty() {
            let empty = if zh {
                "没有可编辑的静态 SOCKS5 节点。订阅自带的前置出口请在源配置中修改。"
            } else {
                "No editable static SOCKS5 nodes. Edit source dialers in the original profile."
            };
            body = body.child(
                label(empty, p.sizes.text_small, 400.0, color(p.text_muted))
                    .w_full()
                    .wrap(),
            );
        } else {
            let mut choices = row().w_full().flex_wrap().gap(6.0);
            for name in &s.chain_manager_candidates {
                let target = name.clone();
                choices = choices.child(self.action(
                    format!("chain-landing-{name}"),
                    name,
                    false,
                    move |s| s.open_chain(target.clone()),
                ));
            }
            body = body.child(choices);
        }
        card(p)
            .key("chain-manager-panel")
            .transition(ui::content_fade_transition())
            .transition_motion(motion::content_enter(), Curve::Instant)
            .padding(14.0)
            .child(body)
    }

    fn chain_editor(&self, draft: &super::profiles::ChainDraft) -> El {
        let p = self.palette;
        let labels = proxy_chain::labels(self.client.preferences.effective_locale());
        let removable = self
            .client
            .chain_profile()
            .is_some_and(|profile| profile.proxy_chains.contains_key(&draft.landing));
        let is_socks = self
            .client
            .snapshot
            .as_ref()
            .and_then(|snap| snap.nodes.get(draft.landing.as_str()))
            .is_some_and(|node| node.node_type.eq_ignore_ascii_case("socks5"));
        let blocked = self.client.chain_block_reason(is_socks);
        let mut editor = col()
            .w_full()
            .gap(8.0)
            .child(self.line(labels.edit, draft.landing.clone()));
        if let Some(reason) = blocked {
            editor = editor.child(label(reason, 11.5, 400.0, color(p.colors.health_error)).wrap());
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
            let query = draft.input.text.trim();
            for name in draft
                .candidates
                .iter()
                .filter(|name| rclash_core::formatting::contains_ignore_ascii_case(name, query))
                .take(4)
            {
                editor = editor.child(
                    press_feel(
                        row()
                            .key(format!("chain-choice-{name}"))
                            .transition(rune::Transition::none())
                            .h(30.0)
                            .px(8.0)
                            .items_center()
                            .radius(p.sizes.radius)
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
        card(p)
            .key(format!("chain-editor-{}", draft.landing))
            .transition(ui::content_fade_transition())
            .transition_motion(motion::content_enter(), Curve::Instant)
            .padding(14.0)
            .child(editor.child(actions))
    }
}
