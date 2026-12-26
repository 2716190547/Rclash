//! The browser controls an existing core. No local runtime or disk secrets.
use crate::{
    icons, tk,
    ui::{self, button, card, color, label, segmented, ButtonKind, Palette},
};
use rclash_backend::MihomoClient;
use rclash_core::{
    config::Preferences,
    formatting::{
        contains_ignore_ascii_case as matches, format_bytes_compact as bytes, format_delay,
    },
    i18n::ZH_CN as T,
    models::{
        ConnectionSnapshot, CoreConfig, CoreConfigPatch, CoreEndpoint, EndpointTransport,
        ProxiesSnapshot, RoutingMode, RuleEntry, TlsMode,
    },
    navigation::NavPage,
    theme::PaletteSpec,
    CoreError,
};
use rclash_state::{proxies, RowIndices};
use rune::{col, el, row, AppHandle, AppSpec, Cx, El, GrowthSpec, ScrollSpec, TextEdit};
use std::sync::Arc;

enum Request {
    Load(NavPage),
    Select(String, String),
    Mode(RoutingMode),
}
enum Data {
    Home(String, CoreConfig),
    Proxies(ProxiesSnapshot),
    Rules(Vec<RuleEntry>),
    Connections(ConnectionSnapshot),
}

async fn load(api: &MihomoClient, action: Request) -> Result<Data, CoreError> {
    let page = match action {
        Request::Load(page) => page,
        Request::Select(group, node) => {
            api.select_proxy(&group, &node).await?;
            NavPage::Proxies
        }
        Request::Mode(mode) => {
            api.patch_configs(&CoreConfigPatch {
                mode: Some(mode),
                ..Default::default()
            })
            .await?;
            NavPage::Home
        }
    };
    Ok(match page {
        NavPage::Home => Data::Home(api.get_version().await?.version, api.get_configs().await?),
        NavPage::Proxies => Data::Proxies(api.get_proxies().await?),
        NavPage::Rules => Data::Rules(api.get_rules().await?),
        NavPage::Connections => Data::Connections(api.get_connections().await?),
        _ => unreachable!(),
    })
}

struct Remote {
    app: AppHandle<Self>,
    api: Option<Arc<MihomoClient>>,
    url: TextEdit,
    token: TextEdit,
    query: TextEdit,
    page: NavPage,
    data: Option<Data>,
    group: Option<String>,
    prefs: Preferences,
    busy: bool,
    error: Option<String>,
    revision: u64,
}

pub fn run_remote() {
    let app = crate::client_app(AppSpec::without_init(
        "Rclash",
        tk::WINDOW_DEFAULT_SIZE,
        view,
    ));
    let handle = app.handle();
    app.init(move || Remote {
        app: handle,
        api: None,
        url: TextEdit::default(),
        token: TextEdit::default().secure(),
        query: TextEdit::default(),
        page: NavPage::Home,
        data: None,
        group: None,
        prefs: Preferences::default(),
        busy: false,
        error: None,
        revision: 0,
    })
    .run();
}

impl Remote {
    fn connect(&mut self) {
        if self.busy {
            return;
        }
        let url = self.url.text.trim();
        let secret = self.token.text.trim();
        let endpoint = CoreEndpoint {
            id: "remote".into(),
            name: "Remote".into(),
            transport: EndpointTransport::Http {
                base_url: url.into(),
                tls_mode: TlsMode::SystemRoots,
            },
            secret: (!secret.is_empty()).then(|| secret.to_owned()),
            is_auto_discovered: false,
            is_verge_managed: false,
            allow_runtime_config_patch: Some(true),
        };
        if !url.contains(['?', '#', '@', '\\']) && !url.chars().any(char::is_whitespace) {
            if let Ok(api) = MihomoClient::new(endpoint) {
                self.api = Some(Arc::new(api));
                self.token = TextEdit::default().secure();
                self.open(NavPage::Home);
                return;
            }
        }
        self.error = Some("请输入完整的 HTTP 或 HTTPS 控制器地址".into());
    }
    fn disconnect(&mut self) {
        self.api = None;
        self.data = None;
        self.error = None;
        self.busy = false;
        self.group = None;
        self.query = TextEdit::default();
        self.token = TextEdit::default().secure();
        self.revision += 1;
    }
    fn open(&mut self, page: NavPage) {
        if self.busy {
            return;
        }
        if page != self.page {
            self.query = TextEdit::default();
            self.data = None;
            self.group = None;
            self.page = page;
        }
        self.request(Request::Load(page));
    }
    fn request(&mut self, action: Request) {
        if self.busy {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        self.busy = true;
        self.error = None;
        self.revision += 1;
        let revision = self.revision;
        let app = self.app.clone();
        let task = async move {
            let result = load(&api, action).await;
            app.update(move |s, _| {
                if s.revision != revision {
                    return;
                }
                s.busy = false;
                match result {
                    Ok(data) => s.data = Some(data),
                    Err(e) => {
                        if matches!(e, CoreError::Unauthorized)
                            || (s.page == NavPage::Home && s.data.is_none())
                        {
                            s.disconnect();
                        }
                        s.error = Some(match e {
                            CoreError::Unauthorized => "认证失败，请重新输入 Secret".into(),
                            CoreError::HttpStatus { status, .. } => {
                                format!("控制器返回 HTTP {status}")
                            }
                            CoreError::Serialization(_) => "无法识别控制器返回的数据".into(),
                            _ if cfg!(target_arch = "wasm32") => {
                                "请求失败，请检查地址、HTTPS 和跨域权限".into()
                            }
                            _ => "请求失败，请检查网络和控制器地址".into(),
                        });
                    }
                }
            });
        };
        wasm_bindgen_futures::spawn_local(task);
    }

    fn login(&self, p: Palette) -> El {
        let hint = |value: &str| label(value, p.sizes.text_label, 500., color(p.text_muted));
        card(p)
            .padding(tk::CARD_PX)
            .gap(tk::GAP_TOOLBAR)
            .child(label(
                "连接远程控制器",
                tk::HOME_TITLE_SIZE,
                650.,
                color(p.text_primary),
            ))
            .child(hint("Mihomo / Concord"))
            .child(hint(&crate::build_label()).wrap())
            .child(
                row().w_full().child(
                    ui::input(&self.url, "url", "https://host:port", p.sizes.header_h, p)
                        .on_edit(|s: &mut Self| &mut s.url),
                ),
            )
            .child(
                row().w_full().child(
                    ui::input(&self.token, "secret", "Secret（可选）", p.sizes.header_h, p)
                        .on_edit(|s: &mut Self| &mut s.token),
                ),
            )
            .child(hint("密钥仅用于本次连接，建议使用 HTTPS。"))
            .child(
                button(
                    "connect",
                    None,
                    "连接",
                    p.sizes.header_h,
                    ButtonKind::Primary,
                    p,
                    Self::connect,
                )
                .w_full(),
            )
    }
    fn content(&self, p: Palette) -> El {
        let ink = color(p.text_primary);
        let muted = color(p.text_muted);
        let Some(data) = &self.data else { return col() };
        let mut panel = col().w_full().gap(tk::GAP_COMPACT);
        let q = self.query.text.trim();
        let (placeholder, indices) = match data {
            Data::Home(version, config) => {
                let mut home = card(p)
                    .padding(tk::CARD_PX)
                    .gap(tk::GAP_CARD)
                    .child(label(&self.url.text, p.sizes.text_section, 600., ink).truncate_fade())
                    .child(label(
                        format!("内核  {version}"),
                        p.sizes.text_label,
                        500.,
                        muted,
                    ))
                    .child(
                        segmented(
                            "mode",
                            config.mode,
                            [
                                ("rule", RoutingMode::Rule, T.mode_rule),
                                ("global", RoutingMode::Global, T.mode_global),
                                ("direct", RoutingMode::Direct, T.mode_direct),
                            ],
                            true,
                            p,
                            |s: &mut Self, m| s.request(Request::Mode(m)),
                        )
                        .h(p.sizes.header_h),
                    );
                for (name, value) in [
                    ("混合端口", config.mixed_port.to_string()),
                    ("HTTP", config.port.to_string()),
                    ("SOCKS", config.socks_port.to_string()),
                    ("IPv6", if config.ipv6 { "开启" } else { "关闭" }.into()),
                ] {
                    home = home.child(
                        row()
                            .w_full()
                            .child(label(name, p.sizes.text_label, 500., muted).grow(1.))
                            .child(label(value, p.sizes.text_label, 600., ink)),
                    );
                }
                return home;
            }
            Data::Proxies(snapshot) => {
                if let Some(g) = snapshot
                    .groups
                    .iter()
                    .find(|g| self.group.as_ref() == Some(&g.name) && g.is_selector() && !g.hidden)
                {
                    panel = panel.child(
                        row()
                            .items_center()
                            .gap(tk::GAP_COMPACT)
                            .child(button(
                                "back",
                                None,
                                "返回",
                                p.sizes.header_h,
                                ButtonKind::Secondary,
                                p,
                                |s: &mut Self| s.select_group(None),
                            ))
                            .child(
                                ui::node_label(&g.name, p.sizes.text_section, 600., ink, ink)
                                    .shrink(),
                            ),
                    );
                    (
                        T.proxies_search_placeholder,
                        proxies::indices(snapshot, g, q, &snapshot.batch_resolver(), &self.prefs),
                    )
                } else {
                    let mut groups = card(p).padding(tk::GAP_COMPACT);
                    let options = proxies::ordered_groups(snapshot, &self.prefs);
                    if options.is_empty() {
                        return label("暂无策略组", p.sizes.text_label, 500., muted);
                    }
                    for (i, g) in options.iter().enumerate() {
                        let mut item = col()
                            .key(format!("group-{i}"))
                            .w_full()
                            .padding(tk::GAP_COMPACT)
                            .gap(tk::GAP_INLINE)
                            .child(ui::node_label(&g.name, p.sizes.text_nav, 600., ink, ink))
                            .child(
                                label(
                                    format!("{}   ·   {}", g.group_type, g.now),
                                    p.sizes.text_body,
                                    500.,
                                    muted,
                                )
                                .truncate_fade(),
                            );
                        if g.is_selector() {
                            let name = g.name.clone();
                            item = item
                                .role("button")
                                .focusable(true)
                                .on_press(move |s: &mut Self| s.select_group(Some(name.clone())));
                        }
                        groups = groups.child(item);
                    }
                    return groups;
                }
            }
            Data::Rules(rules) => (T.rules_search_placeholder, RowIndices::rules(rules, q)),
            Data::Connections(snapshot) => {
                panel = panel.child(label(
                    format!(
                        "{} 条连接    ↑ {}    ↓ {}",
                        snapshot.connections.len(),
                        bytes(snapshot.upload_total),
                        bytes(snapshot.download_total)
                    ),
                    p.sizes.text_label,
                    600.,
                    ink,
                ));
                (
                    T.connections_search_placeholder,
                    if q.is_empty() {
                        RowIndices::All(snapshot.connections.len())
                    } else {
                        RowIndices::Mapped(Arc::new(
                            snapshot
                                .connections
                                .iter()
                                .enumerate()
                                .filter(|(_, r)| {
                                    matches(&r.metadata.host, q)
                                        || matches(r.metadata.destination_ip(), q)
                                        || matches(&r.metadata.process, q)
                                        || matches(&r.rule, q)
                                })
                                .map(|(i, _)| i)
                                .collect(),
                        ))
                    },
                )
            }
        };
        panel = panel.child(
            row().w_full().child(
                ui::input(&self.query, "query", placeholder, p.sizes.header_h, p)
                    .on_edit(|s: &mut Self| &mut s.query),
            ),
        );
        if indices.count() == 0 {
            return panel.child(label("暂无匹配项", p.sizes.text_label, 500., muted));
        }
        let keys = indices.clone();
        panel.child(
            col()
                .w_full()
                .key(format!("items-{:?}-{}", self.page, self.revision))
                .growth(GrowthSpec::default())
                .virtual_rows_key_with(
                    indices.count(),
                    tk::RULE_STACKED_ROW_H,
                    move |_: &Remote, index, emit| {
                        ui::emit_prefixed_hex_key('i', keys.source(index), emit)
                    },
                    move |state: &Remote, index| state.item(indices.source(index), p),
                )
                .virtual_overscan(0.5, 0.25),
        )
    }

    fn select_group(&mut self, group: Option<String>) {
        if self.busy {
            return;
        }
        self.group = group;
        self.query = TextEdit::default();
        self.revision += 1;
    }

    fn item(&self, i: usize, p: Palette) -> El {
        let ink = color(p.text_primary);
        let muted = color(p.text_muted);
        let line = col()
            .w_full()
            .h(tk::RULE_STACKED_ROW_H)
            .px(tk::GAP_COMPACT)
            .py(tk::GAP_COMPACT)
            .gap(tk::GAP_INLINE);
        let (title, detail) = match &self.data {
            Some(Data::Rules(rules)) if i < rules.len() => {
                let r = &rules[i];
                (
                    format!("{}  {}", r.rule_type, r.payload),
                    r.proxy.to_string(),
                )
            }
            Some(Data::Connections(snapshot)) if i < snapshot.connections.len() => {
                let r = &snapshot.connections[i];
                let host = if r.metadata.host.is_empty() {
                    r.metadata.destination_ip()
                } else {
                    r.metadata.host.as_str()
                };
                (
                    format!("{}  {}", host, r.metadata.process),
                    format!(
                        "{}   ↑ {}    ↓ {}",
                        r.rule,
                        bytes(r.upload),
                        bytes(r.download)
                    ),
                )
            }
            Some(Data::Proxies(snapshot)) => {
                let Some(g) = snapshot
                    .groups
                    .iter()
                    .find(|g| Some(&g.name) == self.group.as_ref())
                else {
                    return col();
                };
                let Some(name) = g.all.get(i) else {
                    return col();
                };
                let selected = g.now == *name;
                let group = g.name.clone();
                let node = name.to_string();
                return line
                    .fill(color(if selected {
                        p.selection_bg()
                    } else {
                        p.surface
                    }))
                    .role("button")
                    .checked(selected)
                    .focusable(true)
                    .child(ui::node_label(name, p.sizes.text_nav, 600., ink, ink))
                    .child(label(
                        format!(
                            "{}{}",
                            if selected { "已选择  ·  " } else { "" },
                            format_delay(snapshot.resolve_node_delay(name))
                        ),
                        p.sizes.text_body,
                        500.,
                        muted,
                    ))
                    .on_press(move |s: &mut Self| {
                        if !selected {
                            s.request(Request::Select(group.clone(), node.clone()))
                        }
                    });
            }
            _ => return col(),
        };
        line.child(label(title, p.sizes.text_label, 600., ink).truncate_fade())
            .child(label(detail, p.sizes.text_body, 500., muted).truncate_fade())
    }
}

fn view(s: &Remote, cx: &mut Cx<Remote>) -> El {
    let p = Palette::from(PaletteSpec::resolve("default", cx.system_dark()));
    let [top, right, bottom, left] = cx.safe_area();
    let width = cx.window_size().0 - left - right;
    let pad = tk::NARROW_CONTENT_PAD.max(
        (width
            - if s.api.is_none() {
                tk::NARROW_PAGE_W
            } else {
                tk::DESKTOP_BREAKPOINT
            })
            / 2.,
    );
    let ink = color(p.text_primary);
    let mut header = row()
        .w_full()
        .items_center()
        .gap(tk::GAP_COMPACT)
        .child(icons::brand_symbol_mark(
            "brand",
            tk::SIDEBAR_BRAND_ICON,
            ink,
            color(p.accent),
        ))
        .child(label("Rclash", tk::HOME_TITLE_SIZE, 650., ink))
        .child(el().grow(1.));
    if s.api.is_some() {
        header = header
            .child(button(
                "refresh",
                None,
                if s.busy { "加载中" } else { "刷新" },
                p.sizes.header_h,
                ButtonKind::Tinted,
                p,
                |s: &mut Remote| s.open(s.page),
            ))
            .child(button(
                "disconnect",
                None,
                "断开",
                p.sizes.header_h,
                ButtonKind::Ghost,
                p,
                Remote::disconnect,
            ));
    }
    let mut body = col()
        .w_full()
        .gap(tk::GAP_CARD)
        .py(tk::NARROW_CONTENT_PAD)
        .child(header);
    if let Some(error) = &s.error {
        body = body.child(label(error, p.sizes.text_label, 600., color(p.accent)));
    }
    let dock = tk::DockLayout::for_window(
        cx.window_size(),
        cx.safe_area(),
        cx.keyboard_inset(),
        p.sizes.header_h,
    )
    .filter(|_| s.api.is_some() && width < tk::BOTTOM_NAV_BREAKPOINT);
    if s.api.is_some() {
        if dock.is_none() {
            body = body.child(
                segmented(
                    "pages",
                    s.page,
                    [
                        ("home", NavPage::Home, T.nav_home),
                        ("groups", NavPage::Proxies, T.nav_proxies),
                        ("rules", NavPage::Rules, T.nav_rules),
                        ("conns", NavPage::Connections, T.nav_connections),
                    ],
                    true,
                    p,
                    Remote::open,
                )
                .h(p.sizes.header_h),
            );
        }
        body = body.child(s.content(p));
    } else {
        body = body.child(s.login(p));
    }
    let root = col()
        .w_full()
        .h_full()
        .fill(color(p.bg))
        .pt(top)
        .pb(bottom.max(cx.keyboard_inset())
            + if dock.is_some() {
                tk::DockLayout::RESERVED
            } else {
                0.
            })
        .pl(left + pad)
        .pr(right + pad)
        .child(ui::page_body(
            col()
                .key(format!(
                    "scroll-{}-{:?}-{}",
                    s.api.is_some(),
                    s.page,
                    s.group.is_some()
                ))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body.mount_whole()),
        ));
    if let Some(dock) = dock {
        root.child(
            ui::dock(
                [
                    NavPage::Home,
                    NavPage::Proxies,
                    NavPage::Rules,
                    NavPage::Connections,
                ],
                s.page,
                &T,
                dock.width,
                p,
                Remote::open,
            )
            .absolute(dock.left, dock.top),
        )
    } else {
        root
    }
}
