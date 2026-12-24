use super::*;
use rclash_backend::override_pipeline::dns::supported;
use rclash_core::config::DnsStrategy;

pub(super) fn section(p: &SettingsPage) -> impl IntoElement {
    let SettingsPage {
        store_entity,
        store,
        theme,
        inputs,
        layout,
        reduce_motion,
        ..
    } = *p;
    let zh = store.preferences.effective_locale() == SupportedLocale::ZhCn;
    let draft = &store.dns_draft;
    let choices = [
        (DnsStrategy::Follow, if zh { "跟随配置" } else { "Profile" }),
        (DnsStrategy::Rules, if zh { "规则防护" } else { "Rules" }),
        (DnsStrategy::Custom, if zh { "自定义" } else { "Custom" }),
    ];
    let available = supported(store.preferences.core_engine);
    let policy = if available || store.preferences.dns.strategy != DnsStrategy::Follow {
        render_segmented(
            "dns-strategy",
            Some(draft.strategy as usize),
            choices.len(),
            reduce_motion,
            theme,
        )
        .w(ui_rem(tk::SIDEBAR_MAX_W))
        .max_w_full()
        .children(choices.into_iter().map(|(strategy, label)| {
            let handle = store_entity.clone();
            let button = render_segment(
                format!("dns-{strategy:?}"),
                label,
                draft.strategy == strategy,
                theme,
                move |_, _, cx| {
                    handle.update(cx, |s, cx| {
                        s.dns_draft.strategy = strategy;
                        s.dns_report = None;
                        cx.notify();
                    });
                },
            );
            layout.fit_segment(button, label, theme)
        }))
        .into_any_element()
    } else {
        div()
            .text_color(theme.text_muted)
            .child(choices[0].1)
            .into_any_element()
    };
    let help=match (available,draft.strategy,zh) {
        (false,_,true)=>"托管 DNS 仅适用于 Concord 和 Mihomo。当前内核沿用配置。",
        (false,_,false)=>"Managed DNS requires Concord or Mihomo. This core uses the profile.",
        (_,DnsStrategy::Follow,true)=>"保留订阅和覆写的 DNS。检查发现风险时，可选「规则防护」并保存应用。",
        (_,DnsStrategy::Follow,false)=>"Keep profile DNS. If risks appear, select Rules and save to apply.",
        (_,DnsStrategy::Rules,true)=>"替换 DNS 段。默认使用 Cloudflare DoH，节点、直连和 .cn 使用阿里 DoH。实际出口遵循当前路由模式和规则。",
        (_,DnsStrategy::Rules,false)=>"Replaces DNS. Cloudflare DoH by default, AliDNS for nodes, direct and .cn. Egress follows the active routing mode and rules.",
        (_,DnsStrategy::Custom,true)=>"用下方 YAML 替换 DNS 段，自动启用 DNS 并遵循内核 IPv6 开关。请先检查监听地址与上游。",
        (_,DnsStrategy::Custom,false)=>"Replace DNS with this YAML. DNS is enabled and respects core IPv6. Review listeners and upstreams first.",
    };
    let mut rows = vec![render_setting_row(
        if zh { "DNS 策略" } else { "DNS strategy" },
        Some(help.into()),
        policy,
        theme,
    )
    .into_any_element()];
    if available && draft.strategy == DnsStrategy::Custom {
        rows.push(
            div()
                .w_full()
                .h(ui_rem(tk::DNS_EDITOR_H))
                .child(Editor::new(&inputs.dns_editor).h(relative(1.0)))
                .into_any_element(),
        );
        if store.last_import_report.as_ref().is_some_and(|r| {
            r.skipped_items
                .iter()
                .any(|i| i.feature == "dns_config.yaml")
        }) {
            let handle = store_entity.clone();
            let editor = inputs.dns_editor.clone();
            rows.push(
                render_setting_row(
                    "Clash Verge",
                    Some(
                        if zh {
                            "仅替换上方草稿，应用前请检查内容。"
                        } else {
                            "Replace the draft only. Review before applying."
                        }
                        .into(),
                    ),
                    render_secondary_button(
                        "import-verge-dns",
                        if zh {
                            "读取 dns_config.yaml"
                        } else {
                            "Load dns_config.yaml"
                        },
                        theme,
                        move |_, window, cx| {
                            let Some(result) = handle
                                .read(cx)
                                .last_import_report
                                .as_ref()
                                .map(rclash_backend::importer::read_verge_dns)
                            else {
                                return;
                            };
                            match result {
                                Ok(raw) => {
                                    editor.update(cx, |e, cx| e.set_value(raw, window, cx));
                                }
                                Err(err) => handle.update(cx, |s, cx| {
                                    s.last_error = Some(err.to_string());
                                    cx.notify();
                                }),
                            }
                        },
                    ),
                    theme,
                )
                .into_any_element(),
            );
        }
    }
    if available && draft.strategy != DnsStrategy::Follow {
        let strict = store_entity.clone();
        let sniff = store_entity.clone();
        let strict_help = if zh {
            "开启时覆盖订阅的严格路由和 53 端口接管设置。关闭时跟随配置。"
        } else {
            "Override strict routing and port 53 interception. Off keeps profile settings."
        };
        let sniff_help = if zh {
            "开启后替换嗅探配置，识别 TLS、HTTP 和 QUIC。关闭时跟随原配置。"
        } else {
            "Replace sniffing settings for TLS, HTTP and QUIC. Off keeps the profile setting."
        };
        rows.push(
            render_setting_row(
                if zh {
                    "TUN 严格路由"
                } else {
                    "Strict TUN routing"
                },
                Some(strict_help.into()),
                render_ios_toggle(
                    "dns-strict",
                    draft.strict_route,
                    false,
                    reduce_motion,
                    theme,
                    move |_, _, cx| {
                        strict.update(cx, |s, cx| {
                            s.dns_draft.strict_route = !s.dns_draft.strict_route;
                            cx.notify();
                        });
                    },
                ),
                theme,
            )
            .into_any_element(),
        );
        rows.push(
            render_setting_row(
                if zh {
                    "启用域名嗅探"
                } else {
                    "Enable sniffing"
                },
                Some(sniff_help.into()),
                render_ios_toggle(
                    "dns-sniff",
                    draft.sniffer,
                    false,
                    reduce_motion,
                    theme,
                    move |_, _, cx| {
                        sniff.update(cx, |s, cx| {
                            s.dns_draft.sniffer = !s.dns_draft.sniffer;
                            cx.notify();
                        });
                    },
                ),
                theme,
            )
            .into_any_element(),
        );
    }
    let running = store.session.capabilities.is_managed && store.managed_backend.is_some();
    let scope = match (running, store.tun_enabled, zh) {
        (false, _, true) => "仅用于本地托管内核，启动时校验。外部端点不受影响。",
        (false, _, false) => {
            "Local managed core only. Validated at startup. External endpoints are unchanged."
        }
        (_, true, true) => "TUN 的 53 端口接管不覆盖应用自带的 DoH 或 DoT。",
        (_, true, false) => "Port 53 interception does not cover application DoH or DoT.",
        (_, false, true) => "未启用 TUN。绕过系统代理的应用可能自行解析域名。",
        (_, false, false) => {
            "TUN is off. Apps bypassing the proxy may resolve domains independently."
        }
    };
    let handle = store_entity.clone();
    let audit = store_entity.clone();
    let editor = inputs.dns_editor.clone();
    let actions = div()
        .flex()
        .flex_wrap()
        .gap(ui_rem(tk::GAP_COMPACT))
        .when(running, |row| {
            row.child(render_secondary_button(
                "inspect-dns",
                if zh {
                    "检查运行配置"
                } else {
                    "Inspect DNS"
                },
                theme,
                move |_, _, cx| {
                    audit.update(cx, |s, cx| s.inspect_dns(cx));
                },
            ))
        })
        .when(
            available || store.preferences.dns.strategy != DnsStrategy::Follow,
            |row| {
                row.child(render_primary_button(
                    "apply-dns",
                    if zh {
                        "保存并应用"
                    } else {
                        "Save & apply"
                    },
                    theme,
                    move |_, _, cx| {
                        let raw = editor.read(cx).value().to_string();
                        handle.update(cx, |s, cx| s.apply_dns(raw, cx));
                    },
                ))
            },
        );
    let saved = choices[store.preferences.dns.strategy as usize].1;
    let title = if zh {
        format!("已保存 · {saved}")
    } else {
        format!("Saved · {saved}")
    };
    let detail = store
        .dns_report
        .as_ref()
        .map_or_else(|| scope.to_owned(), |report| format!("{scope}\n{report}"));
    rows.push(render_setting_row(title, Some(detail.into()), actions, theme).into_any_element());
    render_setting_group_with_padding(
        Some(
            if zh {
                "DNS 与防泄漏"
            } else {
                "DNS & privacy"
            }
            .into(),
        ),
        rows,
        theme,
        layout.card_px,
    )
}
