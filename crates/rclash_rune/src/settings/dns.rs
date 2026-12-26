use crate::{
    shell::{tk, Page},
    ui::{
        button, button_base, color, label, segmented, setting_group, setting_row, switch,
        ButtonKind,
    },
    Client,
};
use rclash_backend::{override_pipeline::dns, RuntimeInjection};
use rclash_core::config::{DnsPreferences, DnsStrategy, SupportedLocale};
use rclash_state::managed::{HostCommand, LocalStatus};
use rune::{col, row, text_input, El, TextEdit, TextStyle};
use std::cell::OnceCell;

// Keep the saved YAML in Preferences until the custom editor is actually shown.
pub(crate) struct DnsDraft {
    strategy: DnsStrategy,
    strict_route: bool,
    sniffer: bool,
    yaml: OnceCell<TextEdit>,
}

impl From<&DnsPreferences> for DnsDraft {
    fn from(saved: &DnsPreferences) -> Self {
        Self {
            strategy: saved.strategy,
            strict_route: saved.strict_route,
            sniffer: saved.sniffer,
            yaml: OnceCell::new(),
        }
    }
}

impl DnsDraft {
    fn apply_to(&self, dns: &mut DnsPreferences) {
        dns.strategy = self.strategy;
        dns.strict_route = self.strict_route;
        dns.sniffer = self.sniffer;
        if self.strategy == DnsStrategy::Custom {
            if let Some(edit) = self.yaml.get() {
                dns.custom_yaml.clone_from(&edit.text);
            }
        }
    }
}

#[test]
fn dns_draft_keeps_saved_yaml_until_custom_edits_are_applied() {
    let mut saved = DnsPreferences {
        custom_yaml: "saved".into(),
        ..Default::default()
    };
    let mut draft = DnsDraft::from(&saved);
    assert!(draft.yaml.get().is_none());
    draft.yaml = OnceCell::from(TextEdit::new("edited"));
    draft.apply_to(&mut saved);
    assert_eq!(saved.custom_yaml, "saved");
    draft.strategy = DnsStrategy::Custom;
    draft.apply_to(&mut saved);
    draft.strategy = DnsStrategy::Rules;
    draft.apply_to(&mut saved);
    assert_eq!(saved.custom_yaml, "edited");
}

impl Client {
    pub(super) fn apply_dns(&mut self) {
        let zh = self.preferences.effective_locale() == SupportedLocale::ZhCn;
        if self.profiles.is_busy() || self.local.session.busy() {
            self.settings_error = Some(
                if zh {
                    "请等待当前操作完成后再应用 DNS"
                } else {
                    "Wait for the current operation before applying DNS"
                }
                .into(),
            );
            return;
        }
        self.dns_report = None;
        let tun_enabled = matches!(
            self.local.session.status(),
            LocalStatus::Running(takeover) if takeover.tun
        ) || self.preferences.tun_enabled;
        let mut injection = RuntimeInjection::managed(&self.preferences, tun_enabled);
        self.dns_draft.apply_to(&mut injection.dns);
        if let Err(err) = dns::validate(&injection) {
            self.settings_error = Some(err.to_string());
            return;
        }
        let next = injection.dns;
        let running = self.local.host.is_some()
            && self.session.capabilities.is_managed
            && matches!(self.local.session.status(), LocalStatus::Running(_));
        if !running {
            self.preferences.dns = next;
            self.save_preferences();
            self.settings_error = None;
            self.dns_report = Some(
                if zh {
                    "已保存，启动托管内核时校验并应用。"
                } else {
                    "Saved. Validation and application run at managed startup."
                }
                .into(),
            );
            return;
        }
        let Some(active_id) = self.profiles.active_for_host() else {
            self.settings_error = Some(
                if zh {
                    "请先切换到本地托管配置"
                } else {
                    "Select the local managed profile first"
                }
                .into(),
            );
            return;
        };
        self.settings_error = None;
        if self.try_local_command(HostCommand::Apply(active_id, Some(next))) {
            self.dns_report = Some(
                if zh {
                    "托管内核正在应用 DNS 配置"
                } else {
                    "Applying DNS settings to the managed core"
                }
                .into(),
            );
        }
    }

    pub(super) fn inspect_runtime(&mut self) {
        if !self.session.capabilities.is_managed
            || self.local.host.is_none()
            || self.local.session.busy()
            || !matches!(self.local.session.status(), LocalStatus::Running(_))
        {
            return;
        }
        self.runtime_report = None;
        let engine = self.preferences.core_engine;
        let path = self.profiles.paths().runtime_config_file();
        let epoch = self.session.epoch;
        let zh = self.preferences.effective_locale() == SupportedLocale::ZhCn;
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let raw = std::fs::read_to_string(path)?;
                dns::warnings(&raw, engine, zh)
            })
            .await
            .unwrap_or_else(|e| Err(rclash_core::CoreError::Transport(e.to_string())));
            app.update_if(move |s, _| {
                if s.session.epoch != epoch || s.local.session.busy() {
                    return false;
                }
                s.runtime_report = Some(match result {
                    Ok(items) if items.is_empty() => if zh {
                        "运行配置未发现上述风险。实际出口仍需实测。"
                    } else {
                        "No flagged settings. Actual routing still needs verification."
                    }
                    .into(),
                    Ok(items) => items.join(" · "),
                    Err(error) => rclash_core::buffers::redact_secrets(&error.to_string()),
                });
                true
            });
        });
    }

    #[cfg(rclash_desktop)]
    fn load_verge_dns_draft(&mut self) {
        let Some(report) = self.profiles.import_report.as_ref() else {
            return;
        };
        match rclash_backend::importer::read_verge_dns(report) {
            Ok(raw) => {
                self.dns_draft.yaml = OnceCell::from(TextEdit::new(raw));
                self.settings_error = None;
            }
            Err(err) => self.settings_error = Some(err.to_string()),
        }
    }
}

impl Page<'_> {
    pub(super) fn dns_settings(&self, _width: f32) -> El {
        let p = self.palette;
        let s = self.client;
        let zh = s.preferences.effective_locale() == SupportedLocale::ZhCn;
        let draft = &s.dns_draft;
        let choices = [
            (DnsStrategy::Follow, if zh { "跟随配置" } else { "Profile" }),
            (DnsStrategy::Rules, if zh { "规则防护" } else { "Rules" }),
            (DnsStrategy::Custom, if zh { "自定义" } else { "Custom" }),
        ];
        let available = dns::supported(s.preferences.core_engine);
        let policy = if available || s.preferences.dns.strategy != DnsStrategy::Follow {
            segmented::<Client, DnsStrategy>(
                "dns-strategy",
                draft.strategy,
                [
                    ("dns-Follow", DnsStrategy::Follow, choices[0].1),
                    ("dns-Rules", DnsStrategy::Rules, choices[1].1),
                    ("dns-Custom", DnsStrategy::Custom, choices[2].1),
                ],
                false,
                p,
                |s, strategy| {
                    s.dns_draft.strategy = strategy;
                    s.dns_report = None;
                },
            )
        } else {
            label(choices[0].1, p.sizes.text_body, 400., color(p.text_muted))
        };
        let help = match (available, draft.strategy, zh) {
            (false, _, true) => "托管 DNS 仅适用于 Concord 和 Mihomo。当前内核沿用配置。",
            (false, _, false) => "Managed DNS requires Concord or Mihomo. This core uses the profile.",
            (_, DnsStrategy::Follow, true) => "保留订阅和覆写的 DNS。检查发现风险时，可选「规则防护」并保存应用。",
            (_, DnsStrategy::Follow, false) => "Keep profile DNS. If risks appear, select Rules and save to apply.",
            (_, DnsStrategy::Rules, true) => {
                "替换 DNS 段。默认使用 Cloudflare DoH，节点、直连和 .cn 使用阿里 DoH。实际出口遵循当前路由模式和规则。"
            }
            (_, DnsStrategy::Rules, false) => {
                "Replaces DNS. Cloudflare DoH by default, AliDNS for nodes, direct and .cn. Egress follows the active routing mode and rules."
            }
            (_, DnsStrategy::Custom, true) => {
                "用下方 YAML 替换 DNS 段，自动启用 DNS 并遵循内核 IPv6 开关。请先检查监听地址与上游。"
            }
            (_, DnsStrategy::Custom, false) => {
                "Replace DNS with this YAML. DNS is enabled and respects core IPv6. Review listeners and upstreams first."
            }
        };
        let mut rows = vec![setting_row(
            if zh { "DNS 策略" } else { "DNS strategy" },
            help,
            policy,
            p,
        )];
        if available && draft.strategy == DnsStrategy::Custom {
            rows.push(
                col().w_full().px(14.0).pb(tk::GAP_COMPACT).child(
                    text_input(
                        draft
                            .yaml
                            .get_or_init(|| TextEdit::new(&s.preferences.dns.custom_yaml)),
                        TextStyle::new(p.sizes.text_small, 400.).mono(),
                    )
                    .key("dns-editor")
                    .transition(crate::ui::content_fade_transition())
                    .transition_motion(crate::ui::motion::content_enter(), rune::Curve::Instant)
                    .w_full()
                    .h(tk::DNS_EDITOR_H)
                    .label("DNS YAML")
                    .placeholder(
                        "enable: true\nnameserver: [https://1.1.1.1/dns-query]",
                        color(p.text_muted),
                    )
                    .return_inserts_newline(true)
                    .color(color(p.text_primary))
                    .fill(color(p.code_bg))
                    .border(1., color(p.border))
                    .focus_border(color(p.accent))
                    .padding(10.0)
                    .radius(p.sizes.radius)
                    .continuous_corners()
                    .on_edit(|s: &mut Client| {
                        s.dns_draft.yaml.get_mut().expect("mounted DNS editor")
                    }),
                ),
            );
            #[cfg(rclash_desktop)]
            if s.profiles.import_report.as_ref().is_some_and(|r| {
                r.skipped_items
                    .iter()
                    .any(|i| i.feature == "dns_config.yaml")
            }) {
                rows.push(setting_row(
                    "Clash Verge",
                    if zh {
                        "仅替换上方草稿，应用前请检查内容。"
                    } else {
                        "Replace the draft only. Review before applying."
                    },
                    button::<Client>(
                        "import-verge-dns",
                        None,
                        if zh {
                            "读取 dns_config.yaml"
                        } else {
                            "Load dns_config.yaml"
                        },
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                        Client::load_verge_dns_draft,
                    ),
                    p,
                ));
            }
        }
        if available && draft.strategy != DnsStrategy::Follow {
            #[cfg(rclash_desktop)]
            rows.push(setting_row(
                if zh {
                    "TUN 严格路由"
                } else {
                    "Strict TUN routing"
                },
                if zh {
                    "开启时覆盖订阅的严格路由和 53 端口接管设置。关闭时跟随配置。"
                } else {
                    "Override strict routing and port 53 interception. Off keeps profile settings."
                },
                switch::<Client>(
                    "dns-strict",
                    draft.strict_route,
                    if zh {
                        "TUN 严格路由"
                    } else {
                        "Strict TUN routing"
                    },
                    p,
                    |s| s.dns_draft.strict_route = !s.dns_draft.strict_route,
                ),
                p,
            ));
            rows.push(setting_row(
                if zh {
                    "启用域名嗅探"
                } else {
                    "Enable sniffing"
                },
                if zh {
                    "开启后替换嗅探配置，识别 TLS、HTTP 和 QUIC。关闭时跟随原配置。"
                } else {
                    "Replace sniffing settings for TLS, HTTP and QUIC. Off keeps the profile setting."
                },
                switch::<Client>(
                    "dns-sniff",
                    draft.sniffer,
                    if zh {
                        "启用域名嗅探"
                    } else {
                        "Enable sniffing"
                    },
                    p,
                    |s| s.dns_draft.sniffer = !s.dns_draft.sniffer,
                ),
                p,
            ));
        }
        let running = s.local.host.is_some()
            && s.session.capabilities.is_managed
            && matches!(s.local.session.status(), LocalStatus::Running(_));
        let tun_on = matches!(
            s.local.session.status(),
            LocalStatus::Running(takeover) if takeover.tun
        );
        let scope = match (running, tun_on, zh) {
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
        let mut actions = row().flex_wrap().items_center().gap(tk::GAP_COMPACT);
        if running && !s.local.session.busy() {
            actions = actions.child(button::<Client>(
                "inspect-dns",
                None,
                if zh {
                    "检查运行配置"
                } else {
                    "Inspect runtime config"
                },
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                Client::inspect_runtime,
            ));
        }
        if available || s.preferences.dns.strategy != DnsStrategy::Follow {
            let busy = s.profiles.is_busy() || s.local.session.busy();
            let save_btn = if busy {
                button_base(
                    "apply-dns",
                    None,
                    if zh {
                        "保存并应用"
                    } else {
                        "Save & apply"
                    },
                    p.sizes.control_h,
                    ButtonKind::Primary,
                    p,
                )
                .disabled(true)
                .opacity(0.6)
            } else {
                button::<Client>(
                    "apply-dns",
                    None,
                    if zh {
                        "保存并应用"
                    } else {
                        "Save & apply"
                    },
                    p.sizes.control_h,
                    ButtonKind::Primary,
                    p,
                    Client::apply_dns,
                )
            };
            actions = actions.child(save_btn);
        }
        let saved = choices
            .iter()
            .find(|(strategy, _)| *strategy == s.preferences.dns.strategy)
            .map_or(choices[0].1, |(_, label)| *label);
        let title = if zh {
            format!("已保存 · {saved}")
        } else {
            format!("Saved · {saved}")
        };
        let mut detail = scope.to_owned();
        for report in [&s.dns_report, &s.runtime_report].into_iter().flatten() {
            detail.push('\n');
            detail.push_str(report);
        }
        rows.push(setting_row(title, detail, actions, p));
        setting_group(rows, p)
    }
}
