//! Rune 端共享视觉基座。组件结构与动效沿用 Rplayer，颜色和尺寸对齐 Rclash GPUI。

use crate::{icons, shell::tk};
use rclash_core::{
    models::EndpointHealth,
    theme::{readable, NetworkSemanticColors, PaletteSpec, RgbColor},
};
use rune::{
    col, el, icon, row, text, Color, Curve, Easing, El, Icon, LineCap, LoopSpec, Path, Shape,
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
    pub id: &'static str,
    pub name: &'static str,
    pub is_dark: bool,
    pub bg: RgbColor,
    pub surface: RgbColor,
    pub border: RgbColor,
    pub text_primary: RgbColor,
    pub text_muted: RgbColor,
    pub accent: RgbColor,
    pub code_bg: RgbColor,
    pub preview_color: RgbColor,
    pub colors: NetworkSemanticColors,
}

impl From<PaletteSpec> for Palette {
    fn from(spec: PaletteSpec) -> Self {
        Self {
            id: spec.id,
            name: spec.name,
            is_dark: spec.is_dark,
            bg: spec.bg,
            surface: spec.surface,
            border: spec.border,
            text_primary: spec.text_primary,
            text_muted: spec.text_muted,
            accent: spec.accent,
            code_bg: spec.code_bg,
            preview_color: spec.preview_color,
            colors: spec.network_colors(),
        }
    }
}

impl Palette {
    pub fn pill_bg(&self) -> RgbColor {
        self.text_primary
            .over(self.surface, if self.is_dark { 0.08 } else { 0.06 })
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
        alpha(self.text_primary, if self.is_dark { 0.055 } else { 0.04 })
    }

    pub fn sidebar_hover_bg(&self) -> Color {
        alpha(self.text_primary, if self.is_dark { 0.04 } else { 0.028 })
    }

    pub fn control_bg(&self) -> Color {
        color(self.surface_alt())
    }

    pub fn control_hover_bg(&self) -> Color {
        color(
            self.text_primary
                .over(self.surface, if self.is_dark { 0.13 } else { 0.095 }),
        )
    }

    pub fn hairline(&self) -> Color {
        alpha(self.border, if self.is_dark { 0.85 } else { 0.75 })
    }

    pub fn text_subtle(&self) -> Color {
        alpha(self.text_muted, if self.is_dark { 0.80 } else { 0.78 })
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

    pub const SNAP: Spring = Spring::new(0.22, 0.0);
    pub const SETTLE: Spring = Spring::new(0.28, 0.0);
    pub const REFLOW: Spring = Spring::new(0.34, 0.0);
    pub const POP: Spring = Spring::new(0.24, 0.14);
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
        .radius(tk::RADIUS_CARD)
        .continuous_corners()
        .fill(color(palette.surface))
        .border(1.0, color(palette.border))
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
            .radius(7.0)
            .center()
            .hover_fill(palette.hover_bg())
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
}

pub fn button_style(palette: Palette, kind: ButtonKind) -> ButtonStyle {
    match kind {
        ButtonKind::Primary => ButtonStyle {
            bg: color(palette.accent),
            fg: palette.on_accent_text(),
            border: None,
        },
        ButtonKind::Secondary => ButtonStyle {
            bg: color(palette.surface_alt()),
            fg: color(palette.text_primary),
            border: None,
        },
        ButtonKind::Tinted => ButtonStyle {
            bg: alpha(palette.accent, if palette.is_dark { 0.16 } else { 0.11 }),
            fg: palette.selection_text(),
            border: None,
        },
        ButtonKind::Ghost => ButtonStyle {
            bg: Color::TRANSPARENT,
            fg: color(palette.text_muted),
            border: None,
        },
        ButtonKind::Danger => ButtonStyle {
            bg: alpha(
                palette.colors.health_error,
                if palette.is_dark { 0.16 } else { 0.10 },
            ),
            fg: palette.destructive_text(),
            border: None,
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
    let title = title.into();
    let style = button_style(palette, kind);
    let mut button = row()
        .key(key.into())
        .role("button")
        .label(title.clone())
        .help(title.clone())
        .focusable(true)
        .h(height)
        .px(10.0)
        .gap(6.0)
        .radius(7.0)
        .center()
        .fill(style.bg)
        .hover_brightness(1.04);
    if let Some(border) = style.border {
        button = button.border(1.0, border);
    }
    if let Some(ic) = ic {
        button = button.child(icon_el(ic, 14.0, style.fg));
    }
    press_feel(button.child(label(title, 12.0, 500.0, style.fg))).on_press(on_press)
}

pub fn text_action<S: 'static>(
    key: impl Into<String>,
    title: impl Into<String>,
    palette: Palette,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let title = title.into();
    press_feel(
        row()
            .key(key.into())
            .role("button")
            .label(title.clone())
            .focusable(true)
            .h(26.0)
            .px(6.0)
            .radius(6.0)
            .center()
            .hover_fill(palette.hover_bg())
            .child(label(title, 12.0, 500.0, palette.selection_text())),
    )
    .on_press(on_press)
}

pub fn badge(value: impl Into<String>, bg: Color, fg: Color) -> El {
    row()
        .h(20.0)
        .px(7.0)
        .radius(6.0)
        .center()
        .fill(bg)
        .child(label(value, 10.5, 600.0, fg))
}

pub fn page_header(title: impl Into<String>, trailing: Option<El>, palette: Palette) -> El {
    let mut header = row()
        .w_full()
        .h(tk::HEADER_H)
        .items_center()
        .justify_between()
        .child(label(
            title,
            if trailing.is_some() {
                tk::HOME_TITLE_SIZE
            } else {
                tk::TEXT_TITLE
            },
            600.0,
            color(palette.text_primary),
        ));
    if let Some(trailing) = trailing {
        header = header.child(trailing);
    }
    header
}

pub fn section_header(
    title: impl Into<String>,
    subtitle: Option<impl Into<String>>,
    trailing: Option<El>,
    palette: Palette,
) -> El {
    let mut heading = row().items_center().gap(10.0).child(label(
        title,
        15.0,
        650.0,
        color(palette.text_primary),
    ));
    if let Some(subtitle) = subtitle {
        heading = heading.child(label(subtitle, 12.0, 400.0, color(palette.text_muted)).wrap());
    }
    let mut line = row()
        .w_full()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(heading);
    if let Some(trailing) = trailing {
        line = line.child(trailing);
    }
    line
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
        .h(tk::CONTROL_H)
        .padding(tk::TRACK_INSET)
        .gap(tk::TRACK_INSET)
        .radius(tk::RADIUS)
        .continuous_corners()
        .items_center()
        .fill(color(palette.surface_alt()));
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
            .radius(tk::RADIUS_INNER)
            .continuous_corners()
            .center();
        tab = if fill {
            tab.flex_basis(0.).grow(1.0).min_w(0.0)
        } else {
            tab.px(tk::CONTROL_PX)
        };
        if active {
            tab = tab.child(
                el().key(format!("{group}-active-pill"))
                    .matched(group)
                    .matched_in_place()
                    .matched_motion(motion::slide())
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .radius(tk::RADIUS_INNER)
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
        }
        tab.help(title)
            .child(
                label(
                    title,
                    12.0,
                    if active { 600.0 } else { 500.0 },
                    if active {
                        color(palette.text_primary)
                    } else {
                        color(palette.text_muted)
                    },
                )
                .truncate_fade(),
            )
            .on_press(move |state: &mut S| select(state, value))
    }))
}

pub fn setting_card(title: impl Into<String>, rows: Vec<El>, palette: Palette) -> El {
    let mut card = card(palette);
    for (index, item) in rows.into_iter().enumerate() {
        let item = if index > 0 {
            item.border_sides([1.0, 0.0, 0.0, 0.0], palette.hairline())
        } else {
            item
        };
        card = card.child(item);
    }
    col()
        .w_full()
        .gap(8.0)
        .child(label(title, 12.0, 600.0, color(palette.text_muted)))
        .child(card)
}

pub fn setting_row(
    title: impl Into<String>,
    description: impl Into<String>,
    control: El,
    palette: Palette,
) -> El {
    let description = description.into();
    let mut copy = col()
        .grow(1.0)
        .min_w(120.0)
        .gap(3.0)
        .child(label(title, 13.0, 500.0, color(palette.text_primary)).wrap());
    if !description.is_empty() {
        copy = copy.child(label(description, 11.5, 400.0, color(palette.text_muted)).wrap());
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
    key: &'static str,
    on: bool,
    aria: &str,
    palette: Palette,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    toggle_track(key, on, aria, palette, false, true).on_press(on_press)
}

pub fn toggle_track(
    key: &'static str,
    on: bool,
    aria: &str,
    palette: Palette,
    busy: bool,
    enabled: bool,
) -> El {
    let mut thumb = el()
        .key(format!("{key}-thumb"))
        .absolute(tk::TRACK_INSET, tk::TRACK_INSET)
        .offset(if on { 16. } else { 0. }, 0.)
        .offset_motion(motion::slide())
        .size(16., 16.)
        .radius(8.)
        .fill(Color::srgb(0xffffff))
        .shadow(1., 2.5, palette.thumb_shadow())
        .center();
    if busy {
        thumb = thumb.child(spinner(
            format!("{key}-spin"),
            tk::TEXT_BODY,
            color(palette.accent),
        ));
    }
    el().key(key)
        .role("switch")
        .checked(on)
        .label(aria.to_owned())
        .focusable(enabled && !busy)
        .size(36., 20.)
        .radius(10.)
        .motion(rune::Spring::new(0.20, 0.))
        .fill(if on {
            color(palette.accent)
        } else {
            palette.control_hover_bg()
        })
        .opacity(if enabled { 1. } else { 0.45 })
        .child(thumb)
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

pub fn spinner(key: impl Into<String>, size: f32, ink: Color) -> El {
    el().key(key.into())
        .size(size, size)
        .center()
        .looping(LoopSpec::rotation(0.85))
        .child(icon_el(&icons::LOADER, size, ink))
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

/// 临界阻尼形变弹簧，复用 Rplayer 的播放/暂停按钮动效。
#[derive(Debug, Clone, Copy)]
pub struct Morph {
    last_ms: Option<u64>,
    position: f32,
    velocity: f32,
    target: f32,
}

impl Default for Morph {
    fn default() -> Self {
        Self::settled(false)
    }
}

impl Morph {
    const DAMPING: f32 = 24.0;
    const EPSILON: f32 = 0.002;

    pub fn settled(active: bool) -> Self {
        let position = f32::from(active);
        Self {
            last_ms: None,
            position,
            velocity: 0.0,
            target: position,
        }
    }

    pub fn value(&self) -> f32 {
        self.position.clamp(0.0, 1.0)
    }

    pub fn is_animating(&self) -> bool {
        (self.position - self.target).abs() > Self::EPSILON || self.velocity.abs() > Self::EPSILON
    }

    pub fn step(&mut self, active: bool, now_ms: u64, animate: bool) -> bool {
        let target = f32::from(active);
        let previous = self.position;
        let was_running = self.is_animating();
        if !animate {
            self.last_ms = Some(now_ms);
            self.position = target;
            self.velocity = 0.0;
            self.target = target;
            return (previous - target).abs() > f32::EPSILON || was_running;
        }
        if let Some(last) = self.last_ms.replace(now_ms) {
            let elapsed = now_ms.saturating_sub(last) as f32 / 1000.0;
            // Integrate the previous target, as MarkUI does. A click after a
            // long idle interval must start the new motion, not finish it.
            let dt = if elapsed >= 0.75 {
                elapsed
            } else {
                elapsed.min(1.0 / 30.0)
            };
            let omega = Self::DAMPING * 0.5;
            let displacement = self.position - self.target;
            let slope = self.velocity + omega * displacement;
            let decay = (-omega * dt).exp();
            self.position = self.target + (displacement + slope * dt) * decay;
            self.velocity = (self.velocity - omega * slope * dt) * decay;
        } else {
            self.position = target;
            self.velocity = 0.0;
        }
        self.target = target;
        if !self.is_animating() {
            self.position = target;
            self.velocity = 0.0;
        }
        (self.position - previous).abs() > 0.0005 || was_running != self.is_animating()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PlayButtonAnim {
    plate: Morph,
    glyph: Morph,
    arc_angle: f32,
    arc_last_ms: Option<u64>,
}

impl PlayButtonAnim {
    pub fn new(active: bool) -> Self {
        Self {
            plate: Morph::settled(active),
            glyph: Morph::settled(active),
            arc_angle: 0.0,
            arc_last_ms: None,
        }
    }

    pub fn roundness(&self) -> f32 {
        self.plate.value()
    }

    pub fn pause(&self) -> f32 {
        self.glyph.value()
    }

    pub fn loading(&self) -> f32 {
        (self.plate.value() - self.glyph.value()).max(0.0)
    }

    pub fn arc_angle(&self) -> f32 {
        self.arc_angle
    }

    pub fn is_animating(&self) -> bool {
        self.plate.is_animating() || self.glyph.is_animating()
    }

    pub fn step(&mut self, active: bool, busy: bool, now_ms: u64, animate: bool) -> bool {
        let plate_changed = self.plate.step(active || busy, now_ms, animate);
        let glyph_changed = self.glyph.step(active, now_ms, animate);
        let loading = self.loading();
        let mut arc_changed = false;
        if loading > 0.01 && animate {
            if let Some(last) = self.arc_last_ms.replace(now_ms) {
                let dt = (now_ms.saturating_sub(last) as f32 / 1000.0).min(0.1);
                if dt > 0.0 {
                    self.arc_angle = (self.arc_angle + dt * std::f32::consts::TAU / 1.05)
                        .rem_euclid(std::f32::consts::TAU);
                    arc_changed = true;
                }
            } else {
                arc_changed = true;
            }
        } else {
            self.arc_last_ms = None;
        }
        plate_changed || glyph_changed || arc_changed
    }
}

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub struct PlayButtonStyle {
    pub size: f32,
    pub icon_size: f32,
    pub bg: RgbColor,
    pub fg: RgbColor,
    pub shadow: (f32, f32, Color),
}

/// Rclash 首页主开关：方圆角形变、播放三角到暂停双杠以及缓冲外弧。
pub fn play_pause_button<S: 'static>(
    key: &'static str,
    action: &'static str,
    style: PlayButtonStyle,
    anim: PlayButtonAnim,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let PlayButtonStyle {
        size,
        icon_size,
        bg,
        fg,
        shadow,
    } = style;
    let roundness = anim.roundness();
    let pause = anim.pause();
    let loading = anim.loading();
    let arc_angle = anim.arc_angle();
    let square_radius = tk::HERO_ACTION_RADIUS;
    let glyph_t = smoothstep(0.10, 0.90, pause);
    let bg_color = color(bg);
    let fg_color = color(fg);
    let shape_canvas = rune::canvas_with(move |dims, _| {
        let width = dims[0];
        let height = dims[1];
        let cx = width * 0.5;
        let cy = height * 0.5;
        let half = size * 0.5;
        let radius = square_radius + (half - square_radius) * roundness;
        let edge = half - radius;
        let tangent = edge + 0.552_284_8 * radius;
        let turn = roundness * roundness * (2.0 - roundness) * std::f32::consts::FRAC_PI_2;
        let angle = roundness * std::f32::consts::PI;
        let pulse = 1.0 - 0.095 * angle.sin() - 0.022 * (2.0 * angle).sin();
        let (sin_turn, cos_turn) = turn.sin_cos();
        let transform = |x: f32, y: f32| -> [f32; 2] {
            let sx = x * pulse;
            let sy = y * pulse;
            [
                cx + sx * cos_turn - sy * sin_turn,
                cy + sx * sin_turn + sy * cos_turn,
            ]
        };
        let mut plate = Path::new().move_to(transform(-edge, -half));
        for (rx, ry) in [(1.0_f32, 0.0_f32), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            let rotate = |a: f32, b: f32| transform(a * rx - b * ry, a * ry + b * rx);
            plate = plate.line_to(rotate(edge, -half)).cubic_to(
                rotate(tangent, -half),
                rotate(half, -tangent),
                rotate(half, -edge),
            );
        }
        plate = plate.close();

        let unit = icon_size / 28.0;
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

        let mut shape = Shape::new()
            .fill_path(&plate, bg_color)
            .fill_path(&glyph, fg_color);
        if loading > 0.01 {
            let arc = Path::arc(
                [cx, cy],
                size * (22.0 / 64.0),
                arc_angle,
                arc_angle + std::f32::consts::PI * 1.5,
            );
            shape = shape.stroke_path(
                &arc,
                (size / 26.0).max(1.8),
                LineCap::Round,
                alpha(fg, loading),
            );
        }
        shape
    })
    .size(size, size);

    let radius = square_radius + (size * 0.5 - square_radius) * roundness;
    icon_button_base(key, action)
        .size(size, size)
        .radius(radius)
        .continuous_corners()
        .center()
        .hover_scale(1.015)
        .press_scale(0.96)
        .press_motion(Curve::tween(0.07, Easing::EASE_OUT), motion::POP)
        .shadow(shadow.0, shadow.1, shadow.2)
        .child(shape_canvas)
        .on_press(on_press)
}

#[cfg(test)]
mod tests {
    use super::Morph;

    #[test]
    fn new_target_after_idle_keeps_the_first_frame_and_can_reverse() {
        let mut morph = Morph::default();
        morph.step(false, 0, true);
        assert!(morph.step(true, 5_000, true));
        assert_eq!(morph.value(), 0.);
        morph.step(true, 5_032, true);
        let position = morph.value();
        assert!(position > 0. && position < 1.);
        let velocity = morph.velocity;
        morph.step(false, 5_032, true);
        assert_eq!(morph.value(), position);
        assert_eq!(morph.velocity, velocity);
        morph.step(false, 5_048, false);
        assert_eq!(morph.value(), 0.);
        assert!(!morph.is_animating());
    }
}
