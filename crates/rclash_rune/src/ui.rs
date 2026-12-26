//! Rune 端共享视觉基座。组件结构与动效沿用 Rplayer，颜色和尺寸对齐 Rclash GPUI。

use crate::{icons, tk};
use rclash_core::{
    i18n::I18nStrings,
    models::EndpointHealth,
    navigation::NavPage,
    theme::{readable, NetworkSemanticColors, PaletteSpec, RgbColor},
};
use rclash_state::connection_orbit::Phase;
use rune::{
    col, el, icon, row, text, text_input, Color, Curve, Easing, El, Icon, LoopSpec, Path,
    TextStyle, Transition,
};

pub fn color(rgb: RgbColor) -> Color {
    Color::srgb(rgb.to_hex_u32())
}

pub fn alpha(rgb: RgbColor, a: f32) -> Color {
    Color::srgba_u8(
        rgb.r,
        rgb.g,
        rgb.b,
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    // Keep sizing with the frame's colors so deferred virtual rows use the same metrics.
    pub sizes: &'static tk::Sizes,
    pub compact_controls: bool,
    pub id: &'static str,
    pub is_dark: bool,
    pub bg: RgbColor,
    pub surface: RgbColor,
    pub border: RgbColor,
    pub text_primary: RgbColor,
    pub text_muted: RgbColor,
    pub accent: RgbColor,
    pub code_bg: RgbColor,
    pub colors: NetworkSemanticColors,
}

impl From<PaletteSpec> for Palette {
    fn from(spec: PaletteSpec) -> Self {
        Self {
            sizes: tk::NATIVE_SIZES,
            compact_controls: false,
            id: spec.id,
            is_dark: spec.is_dark,
            bg: spec.bg,
            surface: spec.surface,
            border: spec.border,
            text_primary: spec.text_primary,
            text_muted: spec.text_muted,
            accent: spec.accent,
            code_bg: spec.code_bg,
            colors: spec.network_colors(),
        }
    }
}

impl Palette {
    fn button_font(self, kind: ButtonKind) -> f32 {
        if !self.compact_controls {
            self.sizes.text_body
        } else if matches!(kind, ButtonKind::Primary) {
            tk::BASE_REM_SIZE
        } else {
            self.sizes.text_small
        }
    }

    pub fn sidebar_bg(&self) -> RgbColor {
        if matches!(self.id, "default" | "moss-sage") {
            RgbColor::from_hex(if self.is_dark { 0x161615 } else { 0xEFECE5 })
        } else {
            self.bg
        }
    }

    pub fn surface_alt(&self) -> RgbColor {
        self.text_primary
            .over(self.surface, if self.is_dark { 0.075 } else { 0.055 })
    }

    pub fn selection_bg(&self) -> RgbColor {
        self.accent
            .over(self.surface, if self.is_dark { 0.20 } else { 0.13 })
    }

    pub fn sidebar_selection_bg(&self) -> RgbColor {
        self.accent
            .over(self.surface, if self.is_dark { 0.24 } else { 0.19 })
    }

    pub fn selection_text(&self) -> Color {
        let ink = if self.id == "solarized" {
            RgbColor::from_hex(if self.is_dark { 0xEEE8D5 } else { 0x073642 })
        } else {
            readable(self.accent, &[self.selection_bg()], 4.5)
        };
        color(ink)
    }

    pub fn on_accent_text(&self) -> Color {
        if self.accent.relative_luminance() > 0.32 {
            Color::srgb(0x1B1B1A)
        } else {
            Color::srgb(0xFAF9F6)
        }
    }

    pub fn hover_bg(&self) -> Color {
        alpha(self.text_primary, if self.is_dark { 0.08 } else { 0.06 })
    }

    pub fn sidebar_hover_bg(&self) -> Color {
        alpha(self.text_primary, if self.is_dark { 0.075 } else { 0.055 })
    }

    pub fn control_bg(&self) -> Color {
        alpha(self.text_primary, if self.is_dark { 0.075 } else { 0.055 })
    }

    pub fn control_hover_bg(&self) -> Color {
        alpha(self.text_primary, if self.is_dark { 0.13 } else { 0.095 })
    }

    pub fn hairline(&self) -> Color {
        alpha(self.border, if self.is_dark { 0.85 } else { 0.75 })
    }

    pub fn destructive_text(&self) -> Color {
        Color::srgb(if self.is_dark { 0xFF8A80 } else { 0xB42318 })
    }

    pub fn card_shadow(&self) -> Color {
        if self.is_dark {
            Color::srgba_u8(0, 0, 0, 51)
        } else {
            Color::srgba_u8(0x1C, 0x19, 0x14, 11)
        }
    }

    pub fn thumb_shadow(&self) -> Color {
        if self.is_dark {
            Color::srgba_u8(0, 0, 0, 77)
        } else {
            Color::srgba_u8(0x1C, 0x19, 0x14, 24)
        }
    }

    pub fn delay_color(&self, delay: Option<u32>) -> Color {
        match delay {
            Some(1..=149) => color(self.colors.delay_fast),
            Some(150..=400) => color(self.colors.delay_medium),
            Some(401..) => color(self.colors.delay_slow),
            _ => color(self.colors.delay_timeout),
        }
    }

    pub fn health_color(&self, health: &EndpointHealth) -> Color {
        match health {
            EndpointHealth::Connected => color(self.colors.health_connected),
            EndpointHealth::Reconnecting | EndpointHealth::RequiresSecret => {
                color(self.colors.health_reconnecting)
            }
            EndpointHealth::Disconnected => color(self.text_muted),
            EndpointHealth::Error(_) => color(self.colors.health_error),
        }
    }
}

/// 与 Rplayer、MarkUI 一致的弹簧令牌。
pub mod motion {
    use rune::{Curve, Easing, Spring};

    // MarkUI SlideThumb uses a 200 ms ease-out quint.
    pub fn slide() -> Curve {
        Curve::tween(0.20, Easing::cubic(0.22, 1.0, 0.36, 1.0))
    }

    // Match MarkUI / GPUI FOLDER_EASING for smooth zero-bounce hover swaps.
    pub fn hover_swap() -> Curve {
        Curve::tween(0.16, Easing::cubic(0.32, 0.72, 0.0, 1.0))
    }

    pub fn page_enter() -> Curve {
        Curve::tween(0.18, Easing::cubic(0.22, 1.0, 0.36, 1.0))
    }

    pub fn content_enter() -> Curve {
        Curve::tween(0.15, Easing::cubic(0.22, 1.0, 0.36, 1.0))
    }

    pub const SNAP: Spring = Spring::new(0.22, 0.0);
    pub const SETTLE: Spring = Spring::new(0.28, 0.0);
    pub const REFLOW: Spring = Spring::new(0.34, 0.0);
    // MarkUI Morph: stiffness 144, damping 24, unit mass.
    pub const MORPH: Spring = Spring::from_omega_zeta(12., 1.);
}

// The dashboard updates every second, so a page change may never be
// followed by the two idle seconds Rune needs for its normal rest pass.
pub fn trim_unmounted_view(tx: &mut rune::Tx) {
    tx.request_cold_trim();
    tx.live_only();
}

/// Animate the keyed page once. Its children mount whole and leave with it.
pub fn page_body(body: El) -> El {
    body.on_unmount_any(trim_unmounted_view)
        .transition(Transition::asymmetric(
            Transition::opacity().combined(Transition::offset(0., 5.)),
            Transition::none(),
        ))
        .transition_motion(motion::page_enter(), Curve::Instant)
        .frame_motion(Curve::Instant)
}

pub fn content_fade_transition() -> Transition {
    Transition::asymmetric(
        Transition::opacity().combined(Transition::offset(0., 4.)),
        Transition::none(),
    )
}

pub fn tab_body(body: El) -> El {
    body.transition(content_fade_transition())
        .transition_motion(motion::content_enter(), Curve::Instant)
        .frame_motion(Curve::Instant)
}

pub fn selection_bar(height: f32, palette: Palette) -> El {
    el().w(2.5)
        .h(height)
        .ml(5.0)
        .radius(1.25)
        .shrink()
        .fill(color(palette.accent))
}

/// Use bundled artwork for regional indicator pairs even without an emoji font.
fn node_emoji(text: &str) -> Option<(&'static Icon, &str)> {
    static ICONS: &[Icon] = include!(concat!(env!("OUT_DIR"), "/node_icons.rs"));
    let mut chars = text.chars();
    let first = chars.next()?;
    if !matches!(first, '\u{2600}'..='\u{2BFF}' | '\u{1F000}'..='\u{1FAFF}') {
        return None;
    }
    if ('🇦'..='🇿').contains(&first) && !('🇦'..='🇿').contains(&chars.next()?) {
        return None;
    }
    let rest = chars.as_str();
    let key = &text[..text.len() - rest.len()];
    let index = ICONS.binary_search_by(|icon| icon.name.cmp(key)).ok()?;
    let rest = rest.strip_prefix('\u{fe0f}').unwrap_or(rest);
    if rest.starts_with(['\u{200d}', '\u{fe0e}']) {
        return None;
    }
    Some((&ICONS[index], rest))
}

pub fn node_label(name: &str, size: f32, weight: f32, text_ink: Color, icon_ink: Color) -> El {
    let mut r = row().min_w(0.).shrink().items_center();
    let mut text = name.trim_start();
    for (prefix, ic) in [
        ("♻", &icons::SPARKLES),
        ("🔄", &icons::SHUFFLE),
        ("🔀", &icons::SHUFFLE),
    ] {
        if let Some(rest) = text.strip_prefix(prefix) {
            r = r
                .child(icon_el(ic, size, icon_ink))
                .child(el().w(tk::GAP_INLINE));
            text = rest.trim_start_matches('\u{fe0f}').trim_start();
            break;
        }
    }
    let segment = |value: &str| {
        label(value.to_owned(), size, weight, text_ink)
            .min_w(0.)
            .shrink()
            .truncate_fade()
    };
    let mut cursor = text;
    while let Some((index, ic, rest)) = cursor
        .char_indices()
        .find_map(|(i, _)| node_emoji(&cursor[i..]).map(|(ic, rest)| (i, ic, rest)))
    {
        if index > 0 {
            r = r.child(segment(&cursor[..index]));
        }
        // A recycled proxy row must not leave an SVG fading at its old origin.
        let artwork = icon(ic, size + tk::GAP_INLINE)
            .transition(Transition::none())
            .frame_motion(Curve::Instant);
        r = r.child(artwork);
        cursor = rest;
    }
    if !cursor.is_empty() {
        r = r.child(segment(cursor));
    }
    r
}

#[test]
fn node_emoji_consumes_only_supported_sequences() {
    assert_eq!(node_emoji("🇯🇵 Tokyo").unwrap().1, " Tokyo");
    assert_eq!(node_emoji("🚀️节点").unwrap().1, "节点");
    assert!(node_emoji("🇯A").is_none());
    assert!(node_emoji("🇿🇿").is_none());
    assert!(node_emoji("香港").is_none());
}

pub fn press_feel(el_node: El) -> El {
    el_node
        .press_scale(0.96)
        .press_motion(Curve::tween(0.08, Easing::EASE_OUT), motion::SNAP)
}

pub fn label(value: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight))
        .color(ink)
}

/// Keep live numbers steady while allowing punctuation to keep its natural width.
pub fn metric_digits(value: impl Into<String>, size: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, 700.).features("'tnum' 1"))
        .color(ink)
}

pub fn mono_label(value: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).mono())
        .color(ink)
}

pub fn icon_el(ic: &'static Icon, size: f32, ink: Color) -> El {
    icon(ic, size).color(ink)
}

pub fn card(palette: Palette) -> El {
    col()
        .w_full()
        .radius(palette.sizes.radius_card)
        .continuous_corners()
        .fill(color(palette.surface))
        .border(1.0, color(palette.border))
        .border_layout()
        .shadow(
            1.0,
            if palette.is_dark { 3. } else { 2.5 },
            palette.card_shadow(),
        )
}

pub fn icon_button_base(key: impl Into<String>, action: impl Into<String>) -> El {
    let action = action.into();
    el().key(key.into())
        .role("button")
        .label(action.clone())
        .help(action)
        .focusable(true)
}

pub fn icon_button(
    key: impl Into<String>,
    ic: &'static Icon,
    action: impl Into<String>,
    size: f32,
    icon_size: f32,
    ink: Color,
    palette: Palette,
) -> El {
    press_feel(
        icon_button_base(key, action)
            .size(size, size)
            .radius(palette.sizes.radius)
            .continuous_corners()
            .center()
            .hover_fill(palette.control_hover_bg())
            .child(icon_el(ic, icon_size, ink)),
    )
}

#[derive(Debug, Clone, Copy)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Tinted,
    Ghost,
    Danger,
}

pub struct ButtonStyle {
    pub bg: Color,
    pub fg: Color,
    pub border: Option<Color>,
    pub hover_bg: Option<Color>,
    pub hover_border: Option<Color>,
}

pub fn button_style(palette: Palette, kind: ButtonKind) -> ButtonStyle {
    match kind {
        ButtonKind::Primary => ButtonStyle {
            bg: color(palette.accent),
            fg: palette.on_accent_text(),
            border: None,
            hover_bg: None,
            hover_border: None,
        },
        ButtonKind::Secondary => ButtonStyle {
            bg: palette.control_bg(),
            fg: color(palette.text_primary),
            border: None,
            hover_bg: Some(palette.control_hover_bg()),
            hover_border: None,
        },
        ButtonKind::Tinted => ButtonStyle {
            bg: alpha(palette.accent, if palette.is_dark { 0.16 } else { 0.11 }),
            fg: palette.selection_text(),
            border: None,
            hover_bg: Some(alpha(
                palette.accent,
                if palette.is_dark { 0.24 } else { 0.17 },
            )),
            hover_border: None,
        },
        ButtonKind::Ghost => ButtonStyle {
            bg: Color::TRANSPARENT,
            fg: color(palette.text_muted),
            border: None,
            hover_bg: Some(palette.control_hover_bg()),
            hover_border: None,
        },
        ButtonKind::Danger => ButtonStyle {
            bg: alpha(
                palette.colors.health_error,
                if palette.is_dark { 0.22 } else { 0.14 },
            ),
            fg: palette.destructive_text(),
            border: None,
            hover_bg: Some(alpha(
                palette.colors.health_error,
                if palette.is_dark { 0.30 } else { 0.22 },
            )),
            hover_border: None,
        },
    }
}

pub fn button<S: 'static>(
    key: impl Into<String>,
    ic: Option<&'static Icon>,
    title: impl Into<String>,
    height: f32,
    kind: ButtonKind,
    palette: Palette,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    press_feel(button_base(key, ic, title, height, kind, palette)).on_press(on_press)
}

#[allow(clippy::too_many_arguments)]
pub fn loading_button<S: 'static>(
    key: impl Into<String>,
    ic: &'static Icon,
    spin_ic: &'static Icon,
    title: impl Into<String>,
    height: f32,
    kind: ButtonKind,
    busy: bool,
    palette: Palette,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let key = key.into();
    let title = title.into();
    let style = button_style(palette, kind);
    let icon_color = if busy && !matches!(kind, ButtonKind::Primary) {
        color(palette.accent)
    } else {
        style.fg
    };
    let mut button = row()
        .key(key.clone())
        .transition(Transition::none())
        .role("button")
        .label(title.clone())
        .help(title.clone())
        .focusable(true)
        .h(height)
        .px(tk::CONTROL_PX)
        .gap(6.0)
        .radius(palette.sizes.radius)
        .continuous_corners()
        .center()
        .fill(style.bg);
    button = apply_button_hover(button, &style, palette);
    let glyph = if busy {
        spinning_icon(format!("{key}-spin"), spin_ic, 14.0, icon_color)
    } else {
        icon_el(ic, 14.0, style.fg)
            .key(format!("{key}-icon"))
            .transition(Transition::none())
    };
    press_feel(
        button
            .child(glyph)
            .child(label(title, palette.button_font(kind), 500.0, style.fg)),
    )
    .on_press(on_press)
}

pub fn loading_button_base(
    key: impl Into<String>,
    spin_ic: &'static Icon,
    title: impl Into<String>,
    height: f32,
    kind: ButtonKind,
    palette: Palette,
) -> El {
    let key = key.into();
    let title = title.into();
    let style = button_style(palette, kind);
    let icon_color = if matches!(kind, ButtonKind::Primary) {
        style.fg
    } else {
        color(palette.accent)
    };
    let mut button = row()
        .key(key.clone())
        .transition(Transition::none())
        .role("button")
        .label(title.clone())
        .help(title.clone())
        .h(height)
        .px(tk::CONTROL_PX)
        .gap(6.0)
        .radius(palette.sizes.radius)
        .continuous_corners()
        .center()
        .fill(style.bg);
    if let Some(border) = style.border {
        button = button.border(1.0, border);
    }
    button
        .child(spinning_icon(
            format!("{key}-spin"),
            spin_ic,
            14.0,
            icon_color,
        ))
        .child(label(title, palette.button_font(kind), 500.0, style.fg))
        .disabled(true)
}

fn apply_button_hover(mut button: El, style: &ButtonStyle, palette: Palette) -> El {
    if let Some(border) = style.border {
        button = button.border(1.0, border);
    }
    if let Some(hover_bg) = style.hover_bg {
        button = button.hover_fill(hover_bg);
    } else {
        button = button.hover_brightness(if palette.is_dark { 1.08 } else { 0.93 });
    }
    if let Some(hover_border) = style.hover_border {
        button = button.hover_border(hover_border);
    }
    button
}

pub fn button_base(
    key: impl Into<String>,
    ic: Option<&'static Icon>,
    title: impl Into<String>,
    height: f32,
    kind: ButtonKind,
    palette: Palette,
) -> El {
    let title = title.into();
    let style = button_style(palette, kind);
    let mut button = row()
        .key(key.into())
        .transition(Transition::none())
        .role("button")
        .label(title.clone())
        .help(title.clone())
        .focusable(true)
        .h(height)
        .px(tk::CONTROL_PX)
        .gap(6.0)
        .radius(palette.sizes.radius)
        .continuous_corners()
        .center()
        .fill(style.bg);
    button = apply_button_hover(button, &style, palette);
    if let Some(ic) = ic {
        button = button.child(icon_el(ic, 14.0, style.fg));
    }
    button.child(label(title, palette.button_font(kind), 500.0, style.fg))
}

pub fn text_action_base(key: impl Into<String>, title: impl Into<String>, palette: Palette) -> El {
    press_feel(
        row()
            .key(key.into())
            .transition(Transition::none())
            .role("button")
            .label(title)
            .focusable(true)
            .h(palette.sizes.control_h)
            .px(tk::TITLE_GAP)
            .gap(tk::TITLE_GAP)
            .radius(palette.sizes.radius)
            .center()
            .hover_fill(alpha(
                palette.accent,
                if palette.is_dark { 0.14 } else { 0.08 },
            )),
    )
}

pub fn text_action<S: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    palette: Palette,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let title = title.into();
    text_action_base(key, title.clone(), palette)
        .child(label(
            title,
            palette.sizes.text_label,
            500.,
            palette.selection_text(),
        ))
        .on_press(on_press)
}

pub fn badge(p: Palette, value: impl Into<String>, bg: Color, fg: Color) -> El {
    row()
        .h(20.0)
        .px(6.0)
        .radius(p.sizes.radius_inner)
        .continuous_corners()
        .center()
        .fill(bg)
        .child(label(value, p.sizes.text_small, 500.0, fg))
}

pub fn page_header(
    title: impl Into<String>,
    trailing: Option<El>,
    palette: Palette,
    title_size: f32,
    height: f32,
) -> El {
    let mut header = row()
        .w_full()
        .min_h(height)
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(tk::GAP_TOOLBAR)
        .child(label(title, title_size, 600.0, color(palette.text_primary)));
    if let Some(trailing) = trailing {
        header = header.child(trailing);
    }
    header
}

pub fn segmented<S: 'static, T: Copy + Eq + 'static>(
    group: &'static str,
    selected: T,
    options: impl IntoIterator<Item = (&'static str, T, &'static str)>,
    fill: bool,
    palette: Palette,
    select: fn(&mut S, T),
) -> El {
    let mut strip = row()
        .key(group)
        .role("tablist")
        .h(palette.sizes.control_h)
        .padding(tk::TRACK_INSET)
        .gap(tk::TRACK_INSET)
        .radius(palette.sizes.radius)
        .continuous_corners()
        .items_center()
        .fill(palette.control_bg());
    if fill {
        strip = strip.w_full();
    }
    strip.children(options.into_iter().map(|(key, value, title)| {
        let active = selected == value;
        let mut tab = el()
            .key(key)
            .role("tab")
            .label(title)
            .focusable(true)
            .checked(active)
            .h_full()
            .radius(palette.sizes.radius_inner)
            .continuous_corners()
            .center();
        tab = if fill {
            tab.flex_basis(0.).grow(1.0).min_w(0.0)
        } else {
            tab.px(tk::CONTROL_PX).min_w(0.).shrink()
        };
        if active {
            tab = tab.child(
                el().key(format!("{group}-active-pill"))
                    .transition(Transition::none())
                    .matched(group)
                    .matched_in_place()
                    .matched_motion(motion::slide())
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(palette.sizes.radius_inner)
                    .continuous_corners()
                    .fill(color(if palette.is_dark {
                        RgbColor::from_hex(0xffffff).over(palette.surface, 0.08)
                    } else {
                        palette.surface
                    }))
                    .border(
                        1.,
                        if palette.is_dark {
                            alpha(palette.text_primary, 0.08)
                        } else {
                            alpha(palette.border, 0.55)
                        },
                    )
                    .shadow(1.0, 3.0, palette.thumb_shadow()),
            );
        } else {
            tab = tab.hover_fill(alpha(
                palette.text_primary,
                if palette.is_dark { 0.08 } else { 0.055 },
            ));
        }
        let tab = tab
            .press_scale(0.97)
            .press_motion(Curve::tween(0.07, Easing::EASE_OUT), motion::SNAP);
        tab.help(title)
            .child(
                label(
                    title,
                    if palette.compact_controls {
                        tk::BASE_REM_SIZE
                    } else {
                        palette.sizes.text_label
                    },
                    if active { 600.0 } else { 500.0 },
                    if active {
                        palette.selection_text()
                    } else {
                        color(palette.text_primary.over(palette.surface_alt(), 0.72))
                    },
                )
                .key("seg-label")
                .transition(Transition::none())
                .min_w(0.)
                .shrink()
                .truncate_fade(),
            )
            .on_press(move |state: &mut S| select(state, value))
    }))
}

pub fn setting_group(rows: Vec<El>, palette: Palette) -> El {
    let mut card = card(palette);
    for (index, item) in rows.into_iter().enumerate() {
        let item = if index > 0 {
            item.border_sides([1.0, 0.0, 0.0, 0.0], palette.hairline())
        } else {
            item
        };
        card = card.child(item);
    }
    card
}

pub fn setting_card(title: impl Into<String>, rows: Vec<El>, palette: Palette) -> El {
    col()
        .w_full()
        .gap(tk::GAP_COMPACT)
        .child(label(
            title,
            palette.sizes.text_body,
            600.0,
            color(palette.text_muted),
        ))
        .child(setting_group(rows, palette))
}

pub fn setting_row(
    title: impl Into<String>,
    description: impl Into<String>,
    control: El,
    palette: Palette,
) -> El {
    let description = description.into();
    let mut copy = col().grow(1.0).min_w(120.0).gap(3.0).child(
        label(
            title,
            palette.sizes.text_label,
            500.0,
            color(palette.text_primary),
        )
        .wrap(),
    );
    if !description.is_empty() {
        copy = copy.child(
            label(
                description,
                palette.sizes.text_description,
                400.0,
                color(palette.text_muted),
            )
            .wrap(),
        );
    }
    row()
        .w_full()
        .px(14.0)
        .py(11.0)
        .gap(12.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .child(copy)
        .child(control)
}

pub fn switch<S: 'static>(
    key: impl Into<String>,
    on: bool,
    aria: &str,
    palette: Palette,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    toggle_track(key, on, aria, palette, false, true).on_press(on_press)
}

pub fn toggle_track(
    key: impl Into<String>,
    on: bool,
    aria: &str,
    palette: Palette,
    busy: bool,
    enabled: bool,
) -> El {
    let key = key.into();
    let diameter = palette.sizes.switch_thumb;
    let height = diameter + 2. * tk::TRACK_INSET;
    let mut thumb = el()
        .key(format!("{key}-thumb"))
        .absolute(tk::TRACK_INSET, tk::TRACK_INSET)
        .offset(if on { palette.sizes.switch_travel } else { 0. }, 0.)
        .offset_motion(motion::slide())
        .size(diameter, diameter)
        .radius(diameter / 2.)
        .fill(Color::srgb(0xffffff))
        .shadow(1., 2.5, palette.thumb_shadow())
        .center();
    // Only the offset inside the fixed track should slide when the page reflows.
    #[cfg(target_os = "android")]
    {
        thumb = thumb
            .animated_changes()
            .transition(Transition::none())
            .frame_motion(Curve::Instant);
    }
    if busy {
        thumb = thumb.child(spinner(
            format!("{key}-spin"),
            palette.sizes.text_body,
            color(palette.accent),
        ));
    }
    let target = el()
        .key(key)
        .transition(Transition::none())
        .role("switch")
        .checked(on)
        .label(aria.to_owned())
        .focusable(enabled && !busy)
        .opacity(if enabled { 1. } else { 0.45 });
    let track = |node: El| {
        node.size(height + palette.sizes.switch_travel, height)
            .radius(height / 2.)
            .motion(rune::Spring::new(0.20, 0.))
            .fill(if on {
                color(palette.accent)
            } else {
                palette.control_hover_bg()
            })
            .child(thumb)
    };
    if palette.sizes.mobile {
        target
            .min_h(palette.sizes.touch_target)
            .center()
            .child(track(el()))
    } else {
        track(target)
    }
}

pub fn fade_value(value: El, key: String, rise: f32) -> El {
    value
        .key(key)
        .transition(Transition::asymmetric(
            Transition::opacity().combined(Transition::offset(0., rise)),
            Transition::none(),
        ))
        .transition_motion(Curve::tween(0.22, Easing::EASE_OUT), Curve::Instant)
}

pub fn empty_state(
    ic: &'static Icon,
    title: impl Into<String>,
    description: impl Into<String>,
    action: Option<El>,
    palette: Palette,
) -> El {
    let mut body = col()
        .w_full()
        .py(42.0)
        .gap(10.0)
        .center()
        .child(
            el().size(52.0, 52.0)
                .radius(26.0)
                .center()
                .fill(alpha(palette.accent, 0.12))
                .child(icon_el(ic, 22.0, palette.selection_text())),
        )
        .child(label(title, 15.0, 600.0, color(palette.text_primary)))
        .child(label(description, 12.0, 400.0, color(palette.text_muted)));
    if let Some(action) = action {
        body = body.child(action);
    }
    body
}

pub fn modal_shell<S: 'static>(
    title: impl Into<String>,
    width: f32,
    body: El,
    palette: Palette,
    on_close: impl Fn(&mut S) + 'static,
) -> El {
    let title = title.into();
    el().key("modal-backdrop")
        .role("dialog")
        .label(title.clone())
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(Color::srgba_u8(
            0,
            0,
            0,
            if palette.is_dark { 142 } else { 96 },
        ))
        .transition(Transition::opacity())
        .transition_motion(
            Curve::tween(0.16, Easing::EASE_OUT),
            Curve::tween(0.12, Easing::EASE_IN),
        )
        .child(
            col()
                .key("modal-card")
                .w(width)
                .pt(18.0)
                .pr(20.0)
                .pb(20.0)
                .pl(20.0)
                .gap(14.0)
                .radius(16.0)
                .continuous_corners()
                .fill(color(palette.surface))
                .border(1.0, color(palette.border))
                .shadow(
                    20.0,
                    48.0,
                    Color::srgba_u8(0, 0, 0, if palette.is_dark { 112 } else { 42 }),
                )
                .transition(
                    Transition::scale(0.96)
                        .combined(Transition::offset(0.0, 10.0))
                        .combined(Transition::opacity()),
                )
                .transition_motion(
                    Curve::tween(0.20, Easing::EASE_OUT),
                    Curve::tween(0.13, Easing::EASE_IN),
                )
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(label(title, 16.5, 600.0, color(palette.text_primary)))
                        .child(
                            icon_button(
                                "modal-close",
                                &icons::CLOSE,
                                "关闭",
                                30.0,
                                16.0,
                                color(palette.text_muted),
                                palette,
                            )
                            .on_press(on_close),
                        ),
                )
                .child(body),
        )
}

pub fn spinning_icon(key: impl Into<String>, ic: &'static Icon, size: f32, ink: Color) -> El {
    // Attach the rotation loop directly on the icon leaf so Rune takes its
    // zero-cost GPU RotationSlot fast path instead of rebuilding the tree.
    icon_el(ic, size, ink)
        .key(key.into())
        .transition(Transition::none())
        .inert()
        .looping(LoopSpec::rotation(0.85))
}

pub fn spinner(key: impl Into<String>, size: f32, ink: Color) -> El {
    spinning_icon(key, &icons::LOADER, size, ink)
}

pub fn pulsing_dot(
    key: impl Into<String>,
    size: f32,
    ink: Color,
    pulse: bool,
    reduce_motion: bool,
) -> El {
    let mut dot = el()
        .key(key.into())
        .size(size, size)
        .radius(size * 0.5)
        .fill(ink);
    if pulse && !reduce_motion {
        dot = dot.looping(LoopSpec::opacity(1.1, 0.0, 0.38, 1.0));
    }
    dot
}

pub fn pulsing_bar(
    key: impl Into<String>,
    width: f32,
    height: f32,
    ink: Color,
    reduce_motion: bool,
) -> El {
    let mut bar = el()
        .key(key.into())
        .transition(Transition::none())
        .w(width)
        .h(height)
        .radius(height * 0.5)
        .fill(ink);
    if !reduce_motion {
        bar = bar.looping(LoopSpec::opacity(1.1, 0.0, 0.28, 0.78));
    } else {
        bar = bar.opacity(0.55);
    }
    bar
}

// Rune retains the spring velocity and samples the shape at paint time.
pub fn mix_progress(from: &f32, to: &f32, t: f32) -> f32 {
    from + (to - from) * t.clamp(0., 1.)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

static POWER_ARC: Icon = Icon::svg(
    "power-arc",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="8 8 48 48"><path d="M54 32 A22 22 0 1 1 32 10" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>"#,
);

#[derive(Clone, Copy)]
pub struct PowerButtonState {
    pub phase: Phase,
    pub core_ready: bool,
    pub pending: bool,
    pub animate: bool,
}

impl PowerButtonState {
    pub fn spring(self) -> rune::Spring {
        if self.animate {
            motion::MORPH
        } else {
            rune::Spring::NONE
        }
    }
}

/// 底盘在点击时开始变形，端口就绪后切换字形。关闭时两者同步复位。
pub fn play_pause_button<S: 'static>(
    key: &'static str,
    action: &'static str,
    palette: Palette,
    state: PowerButtonState,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    let size = tk::HERO_ACTION_SIZE;
    let bg = color(palette.accent);
    let fg = palette.on_accent_text();
    let spring = state.spring();
    let phase = state.phase;
    let half = size * 0.5;
    let round = phase != Phase::Idle;
    let pause = f32::from(state.core_ready);
    let glyph_size = tk::HERO_ACTION_ICON;
    let face = |key: &'static str, edge: f32| {
        let inset = (size - edge) * 0.5;
        el().key(key)
            .transition(Transition::none())
            .absolute(inset, inset)
            .size(edge, edge)
            .inert()
    };

    // Rune can turn a solid leaf box directly, without an offscreen layer.
    // Keep the hit target, glyph and loading arc out of that rotation.
    let plate = face("power-plate", size)
        .fill(bg)
        .radius(if round { half } else { tk::HERO_ACTION_RADIUS })
        .rotate(if round {
            std::f32::consts::FRAC_PI_2
        } else {
            0.
        })
        .motion(spring);

    // Match GPUI's `play_pause_glyph`: smoothstep delay lets the plate lead
    // and settle last in either direction.
    let glyph = face("power-symbol", glyph_size)
        .reflow_motion(spring)
        .shape_between_morph([], pause, spring, mix_progress, move |_, pose, shape| {
            let raw = pose.copied().unwrap_or(pause);
            let glyph_t = smoothstep(0.10, 0.90, raw);
            let cx = glyph_size * 0.5;
            let cy = cx;
            let unit = glyph_size / 28.0;
            let mix = |a: f32, b: f32| unit * (a + (b - a) * glyph_t - 14.0);
            let point = |x: f32, y: f32, u: f32, v: f32| [cx + mix(x, u), cy + mix(y, v)];
            let mirror = |pt: [f32; 2]| [pt[0], 2.0 * cy - pt[1]];
            let join = 3.5 + (14.0 - 9.4) * (12.0 - 3.5) / (24.5 - 9.4);
            let left = [
                point(6.0, 5.4, 4.0, 5.0),
                point(6.0, 1.6, 4.0, 3.0),
                point(9.4, 3.5, 6.0, 3.0),
                point(14.0, join, 9.0, 3.0),
                point(14.0, join, 11.0, 3.0),
                point(14.0, join, 11.0, 5.0),
            ];
            let right = [
                point(14.0, join, 17.0, 5.0),
                point(14.0, join, 17.0, 3.0),
                point(14.0, join, 19.0, 3.0),
                point(24.5, 12.0, 22.0, 3.0),
                point(26.0, 13.0, 24.0, 3.0),
                point(26.0, 14.0, 24.0, 5.0),
            ];
            let mut glyph = Path::new();
            for [a, ab, b, c, cd, d] in [left, right] {
                glyph = glyph
                    .move_to(a)
                    .quad_to(ab, b)
                    .line_to(c)
                    .quad_to(cd, d)
                    .line_to(mirror(d))
                    .quad_to(mirror(cd), mirror(c))
                    .line_to(mirror(b))
                    .quad_to(mirror(ab), mirror(a))
                    .close();
            }

            shape.fill_path(&glyph, fg)
        });

    let mut artwork = el()
        .key("power-artwork")
        .transition(Transition::none())
        .size(size, size)
        .child(plate)
        .child(glyph);
    #[cfg(target_os = "android")]
    {
        artwork = artwork.animated_changes().frame_motion(Curve::Instant);
    }

    if phase == Phase::Starting && !state.core_ready {
        let edge = size * (48. / 64.);
        let inset = (size - edge) * 0.5;
        let mut arc = icon(&POWER_ARC, edge)
            .key("power-loading")
            .transition(Transition::none())
            .absolute(inset, inset)
            .color(fg)
            .inert();
        if state.animate {
            arc = arc.looping(LoopSpec::rotation(1.05));
        }
        artwork = artwork.child(arc);
    }

    let target = icon_button_base(key, action)
        .transition(Transition::none())
        .absolute(0., 0.)
        .size(size, size)
        .radius(tk::HERO_ACTION_RADIUS)
        .disabled(state.pending);
    artwork.child(if state.pending {
        target
    } else {
        target.on_press(on_press)
    })
}

/// Fixed 22-byte stack buffer matching Rune's inline `RowKey` storage limit.
pub(crate) struct RowKeyBuf {
    buf: [u8; 22],
    len: usize,
}

impl RowKeyBuf {
    fn new() -> Self {
        Self {
            buf: [0; 22],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        // SAFETY: `fmt::Write` and byte pushes below only write valid UTF-8.
        unsafe { std::str::from_utf8_unchecked(&self.buf[..self.len]) }
    }

    fn push_byte(&mut self, byte: u8) -> std::fmt::Result {
        debug_assert!(byte.is_ascii());
        if self.len >= self.buf.len() {
            return Err(std::fmt::Error);
        }
        self.buf[self.len] = byte;
        self.len += 1;
        Ok(())
    }

    fn push_base36(&mut self, mut value: u64) -> std::fmt::Result {
        const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let mut tmp = [0u8; 13];
        let mut count = 0;
        loop {
            tmp[count] = DIGITS[(value % 36) as usize];
            count += 1;
            value /= 36;
            if value == 0 {
                break;
            }
        }
        for i in (0..count).rev() {
            self.push_byte(tmp[i])?;
        }
        Ok(())
    }
}

impl std::fmt::Write for RowKeyBuf {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let bytes = s.as_bytes();
        if self.len + bytes.len() > self.buf.len() {
            return Err(std::fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

pub(crate) fn group_key_hash(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut hasher);
    hasher.finish()
}

pub(crate) fn emit_connection_row_key(
    row: &rclash_core::models::ConnectionKey,
    emit: &mut dyn FnMut(&str),
) {
    use std::fmt::Write;
    let mut buf = RowKeyBuf::new();
    if let Some(seq) = row.closed_sequence {
        let _ = write!(&mut buf, "c{seq}");
        emit(buf.as_str());
        return;
    }
    let id = row.id.as_ref();
    if id.len() <= 21 && write!(&mut buf, "a{id}").is_ok() {
        emit(buf.as_str());
        return;
    }
    use std::hash::{Hash, Hasher};
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let hash_with = |seed: u8| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        seed.hash(&mut hasher);
        id.hash(&mut hasher);
        hasher.finish()
    };
    let mut bits = (u128::from(hash_with(0)) << 64) | u128::from(hash_with(1));
    let _ = buf.push_byte(b'h');
    // 21 base64url chars carry 126 bits in exact 22 bytes inline storage.
    for _ in 0..21 {
        let _ = buf.push_byte(B64[(bits & 0x3f) as usize]);
        bits >>= 6;
    }
    emit(buf.as_str());
}

pub(crate) fn emit_prefixed_hex_key(prefix: char, value: usize, emit: &mut dyn FnMut(&str)) {
    use std::fmt::Write;
    let mut buf = RowKeyBuf::new();
    let _ = write!(&mut buf, "{prefix}{value:x}");
    emit(buf.as_str());
}

pub(crate) fn emit_group_row_key(
    prefix: u8,
    group_hash: u64,
    columns: usize,
    index: usize,
    emit: &mut dyn FnMut(&str),
) {
    let mut buf = RowKeyBuf::new();
    // 36^9 ≈ 1.0e14 fits in 9 bytes, keeping "p<9>-<cols>-<idx>" within 22 bytes.
    let _ = buf.push_byte(prefix);
    let _ = buf.push_base36(group_hash % 101_559_956_668_416);
    let _ = buf.push_byte(b'-');
    let _ = buf.push_base36(columns as u64);
    let _ = buf.push_byte(b'-');
    let _ = buf.push_base36(index as u64);
    emit(buf.as_str());
}

pub fn input(
    edit: &rune::TextEdit,
    key: &'static str,
    label: &'static str,
    height: f32,
    p: Palette,
) -> El {
    let font = TextStyle::new(p.sizes.text_body, 400.);
    text_input(edit, font.clone())
        .key(key)
        .single_line()
        .label(label)
        .placeholder(label, color(p.text_muted))
        .color(color(p.text_primary))
        .grow(1.)
        .shrink()
        .min_w(0.)
        .h(height)
        .py(((height - font.line_px()) * 0.5).max(0.))
        .px(10.0)
        .radius(p.sizes.radius)
        .continuous_corners()
        .fill(color(p.surface))
        .border(1., color(p.border))
        .focus_border(color(p.accent))
}

pub fn nav_icon(target: NavPage) -> &'static Icon {
    use rclash_core::navigation::NavPage::*;
    match target {
        Home => &icons::HOUSE,
        Proxies => &icons::GLOBE,
        Profiles => &icons::LAYERS,
        Connections => &icons::ACTIVITY,
        Rules => &icons::LIST_FILTER,
        Logs => &icons::TERMINAL,
        Settings => &icons::SETTINGS,
    }
}

/// A single sliding selection sits behind the four hit targets.
pub fn dock<S: 'static>(
    pages: [NavPage; 4],
    selected: NavPage,
    strings: &'static I18nStrings,
    width: f32,
    p: Palette,
    select: fn(&mut S, NavPage),
) -> El {
    let inset = tk::DOCK_INSET;
    let height = tk::DOCK_HEIGHT;
    let tab = (width - inset * 2.).max(1.) / pages.len() as f32;
    let active = pages.iter().position(|&page| page == selected).unwrap_or(0);
    let mut bar = row()
        .key("navigation-dock")
        .size(width, height)
        .px(inset)
        .radius(height / 2.)
        .fill(color(p.surface))
        .border(1., p.hairline())
        .shadow(tk::TITLE_GAP, tk::DOCK_SHADOW_BLUR, p.thumb_shadow())
        .child(
            el().key("dock-selection")
                .absolute(inset, inset)
                .size(tab, height - 2. * inset)
                .radius(height / 2. - inset)
                .fill(color(p.selection_bg()))
                .offset(tab * active as f32, 0.)
                .offset_motion(motion::SNAP),
        );
    // The keyboard can remove the dock while the page takes its space.
    bar = bar
        .transition(Transition::none())
        .mount_whole()
        .frame_motion(Curve::Instant);
    for page in pages {
        let on = selected == page;
        let title = page.title(strings);
        let ink = if on {
            p.selection_text()
        } else {
            color(readable(p.text_muted, &[p.surface], 4.5))
        };
        bar = bar.child(
            press_feel(
                col()
                    .key(format!("nav-{page:?}"))
                    .role("tab")
                    .focusable(true)
                    .checked(on)
                    .label(title)
                    .size(tab, height)
                    .center()
                    .gap(tk::TRACK_INSET)
                    .child(icon_el(nav_icon(page), tk::DOCK_ICON, ink))
                    .child(
                        label(title, tk::DOCK_LABEL, if on { 650. } else { 500. }, ink)
                            .max_w_full()
                            .truncate_fade(),
                    ),
            )
            .on_press(move |s: &mut S| select(s, page)),
        );
    }
    bar
}
