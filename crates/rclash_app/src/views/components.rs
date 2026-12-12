use gpui::prelude::*;
use gpui::*;
use rclash_core::config::CustomThemePreferences;
use rclash_core::formatting::format_delay;
use rclash_core::i18n::I18nStrings;
use rclash_core::theme::PaletteSpec;
use std::sync::Arc;

use crate::assets::{BRAND_SYMBOL_BRIDGE_PATH, BRAND_SYMBOL_INK_PATH};
use crate::platform;
use crate::state::AppStore;
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::slide_thumb::{SlideThumb, SlotLayout};
use crate::views::{card, motion, svg_icon, ui_rem, with_tooltip, TooltipView};

struct ProxyGroupDrag(String);

struct ProxyGroupPreview {
    name: String,
    theme: ThemeColors,
}

impl Render for ProxyGroupPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        card(&self.theme)
            .px(ui_rem(tk::CONTROL_PX))
            .py(ui_rem(tk::TITLE_GAP))
            .text_size(ui_rem(tk::TEXT_BODY))
            .text_color(self.theme.text_primary)
            .child(self.name.clone())
    }
}

pub fn proxy_group_grip(theme: &ThemeColors) -> impl IntoElement {
    svg_icon("icons/grip-vertical.svg", tk::TEXT_BODY, theme.text_muted)
}

pub fn reorderable_proxy_group(
    element: Stateful<Div>,
    name: &str,
    store: &Entity<AppStore>,
    theme: &ThemeColors,
    selectors_only: bool,
) -> Stateful<Div> {
    let target = name.to_owned();
    let highlight = theme.control_selection_bg();
    let preview_theme = theme.clone();
    let store = store.clone();
    element
        .cursor(CursorStyle::OpenHand)
        .on_drag(ProxyGroupDrag(name.to_owned()), move |group, _, _, cx| {
            cx.new(|_| ProxyGroupPreview {
                name: group.0.clone(),
                theme: preview_theme.clone(),
            })
        })
        .drag_over::<ProxyGroupDrag>(move |style, _, _, _| style.bg(highlight))
        .on_drop(move |dragged: &ProxyGroupDrag, _, cx| {
            store.update(cx, |store, cx| {
                store.reorder_proxy_group(&dragged.0, &target, selectors_only, cx);
            });
        })
}

/// Dual-color pure-vector Cantilever Stargate brand symbol (ink layer + accent bridge).
pub fn render_brand_symbol(size_px: f32, theme: &ThemeColors) -> impl IntoElement {
    div()
        .relative()
        .size(ui_rem(size_px))
        .flex_shrink_0()
        .child(
            svg()
                .path(BRAND_SYMBOL_INK_PATH)
                .absolute()
                .inset_0()
                .size_full()
                .text_color(theme.text_primary),
        )
        .child(
            svg()
                .path(BRAND_SYMBOL_BRIDGE_PATH)
                .absolute()
                .inset_0()
                .size_full()
                .text_color(theme.accent),
        )
}

pub fn render_section_title(text: impl Into<SharedString>, theme: &ThemeColors) -> impl IntoElement {
    div()
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted)
        .child(text.into())
}

pub fn render_help_text(text: impl Into<SharedString>, theme: &ThemeColors) -> impl IntoElement {
    div()
        .text_size(ui_rem(tk::TEXT_BODY))
        .text_color(theme.text_muted)
        .child(text.into())
}

pub fn render_section(
    title: Option<SharedString>,
    body: impl IntoElement,
    theme: &ThemeColors,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::TITLE_GAP))
        .when_some(title, |el, title| el.child(render_section_title(title, theme)))
        .child(body)
}

/// One settings row: label (+ optional description) on the left, a control on the right.
pub fn render_setting_row(
    label: impl Into<SharedString>,
    desc: Option<SharedString>,
    trailing: impl IntoElement,
    theme: &ThemeColors,
) -> impl IntoElement {
    div()
        .w_full()
        .py(ui_rem(tk::ROW_PY))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x_4()
        .gap_y_2()
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_0p5()
                .min_w(ui_rem(96.0))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_LABEL))
                        .text_color(theme.text_primary)
                        .child(label.into()),
                )
                .when_some(desc, |el, desc| {
                    el.child(
                        div()
                            .text_size(ui_rem(tk::TEXT_BODY))
                            .text_color(theme.text_muted)
                            .child(desc),
                    )
                }),
        )
        .child(div().max_w_full().flex_shrink_0().child(trailing))
}

/// A one-layer card of setting rows separated by hairlines.
pub fn render_setting_group(
    title: Option<SharedString>,
    rows: Vec<AnyElement>,
    theme: &ThemeColors,
) -> impl IntoElement {
    let count = rows.len();
    render_section(
        title,
        div()
            .flex()
            .flex_col()
            .px(ui_rem(tk::CARD_PX))
            .rounded(ui_rem(tk::RADIUS_CARD))
            .bg(theme.card_bg())
            .border_1()
            .border_color(theme.card_border())
            .shadow(theme.card_shadow())
            .children(rows.into_iter().enumerate().map(|(i, row)| {
                div()
                    .when(i + 1 < count, |el| el.border_b_1().border_color(theme.hairline()))
                    .child(row)
            })),
        theme,
    )
}

/// Neutral button: filled, no outline, fixed control height.
pub fn render_secondary_button<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(ElementId::Name(id.into()))
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.control_bg())
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_primary)
        .cursor_pointer()
        .hover(|s| s.bg(theme.control_hover_bg()))
        .active(|s| s.opacity(0.84))
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into())
}

/// Primary accent button: filled, fixed control height.
pub fn render_primary_button<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(ElementId::Name(id.into()))
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.accent)
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.on_accent_text())
        .cursor_pointer()
        .hover(|s| s.opacity(0.90))
        .active(|s| s.opacity(0.78))
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into())
}

/// Restrained paper-surface outline button with optional leading icon.
pub fn render_outline_button<F>(
    id: impl Into<SharedString>,
    icon_path: Option<&'static str>,
    label: impl Into<SharedString>,
    theme: &ThemeColors,
    handler: F,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(ElementId::Name(id.into()))
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .bg(theme.card_bg())
        .border_1()
        .border_color(theme.card_border())
        .shadow(theme.card_shadow())
        .flex()
        .items_center()
        .justify_center()
        .gap(ui_rem(6.0))
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_primary)
        .cursor_pointer()
        .hover(|s| s.bg(theme.control_bg()))
        .active(|s| s.opacity(0.84))
        .on_mouse_down(MouseButton::Left, handler)
        .when_some(icon_path, |el, path| {
            el.child(svg_icon(path, 13.0, theme.text_muted))
        })
        .child(label.into())
}

/// Destructive soft button: tinted red fill, fixed control height.
pub fn render_destructive_button<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(ElementId::Name(id.into()))
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.route_reject.opacity(0.14))
        .hover(|s| s.bg(theme.route_reject.opacity(0.22)))
        .active(|s| s.opacity(0.84))
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.destructive_text())
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HeroActionTone {
    Primary,
    Neutral,
    Destructive,
}

/// Prominent hero CTA button for top-level start/stop/connect actions.
/// Smoothly morphs fill & border via `AnimatedBg` and shows a spinning loader when `loading`.
#[allow(clippy::too_many_arguments)]
pub fn render_hero_action_button<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    tone: HeroActionTone,
    loading: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let (bg, border, fg, icon_fg, hover_bg, hover_border, tone_tag) = match tone {
        HeroActionTone::Primary => {
            let fg = ThemeColors::readable_on(theme.on_accent_text(), [theme.accent]);
            (
                theme.accent,
                theme.accent,
                fg,
                fg,
                theme.accent.opacity(0.90),
                theme.accent.opacity(0.90),
                "pri",
            )
        }
        HeroActionTone::Neutral => (
            theme.card_bg(),
            theme.card_border(),
            theme.text_primary,
            theme.text_muted,
            theme.control_bg(),
            theme.card_border(),
            "neu",
        ),
        HeroActionTone::Destructive => {
            let fg = theme.destructive_text();
            let bg = theme
                .health_error
                .opacity(if theme.is_dark { 0.18 } else { 0.11 });
            let border = theme
                .health_error
                .opacity(if theme.is_dark { 0.42 } else { 0.30 });
            let hover_bg = theme
                .health_error
                .opacity(if theme.is_dark { 0.28 } else { 0.18 });
            let hover_border = theme.health_error.opacity(0.55);
            let fg = ThemeColors::readable_on(fg, [theme.bg.blend(bg), theme.bg.blend(hover_bg)]);
            (bg, border, fg, fg, hover_bg, hover_border, "dst")
        }
    };

    let icon_el = if loading {
        motion::spinning_icon(
            format!("{id_str}-spin"),
            "icons/loader-circle.svg",
            15.5,
            icon_fg,
            reduce_motion,
        )
    } else {
        svg_icon(icon_path, 15.5, icon_fg).into_any_element()
    };

    let content = motion::fade_in_value(
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .gap(ui_rem(8.0))
            .text_size(ui_rem(tk::TEXT_SUBTITLE))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(fg)
            .child(icon_el)
            .child(label.into()),
        format!("{id_str}-content-{tone_tag}-{loading}"),
        reduce_motion,
    );

    div()
        .id(ElementId::Name(id_str.clone()))
        .relative()
        .h(ui_rem(tk::HERO_CTA_H))
        .min_w(ui_rem(tk::HERO_CTA_MIN_W))
        .px(ui_rem(tk::HERO_CTA_PX))
        .rounded(ui_rem(tk::RADIUS_CARD))
        .overflow_hidden()
        .shadow(theme.card_shadow())
        .flex()
        .items_center()
        .justify_center()
        .when(loading, |el| el.opacity(0.92).cursor_default())
        .when(!loading, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover_bg).border_color(hover_border))
                .active(|s| s.opacity(0.84))
                .on_mouse_down(MouseButton::Left, handler)
        })
        .child(motion::animated_bg(
            format!("{id_str}-bg"),
            bg,
            Some(border),
            tk::RADIUS_CARD,
            reduce_motion,
        ))
        .child(content)
}

/// Paper-elevated square icon button matching `HERO_CTA_H` for page headers.
pub fn render_header_icon_button<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    tooltip_text: impl Into<String>,
    theme: &ThemeColors,
    handler: F,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let tip = tooltip_text.into();
    let tip_colors = theme.tooltip_colors();
    let hover_bg = theme.control_bg();
    div()
        .id(ElementId::Name(id.into()))
        .size(ui_rem(tk::HERO_CTA_H))
        .rounded(ui_rem(tk::RADIUS_CARD))
        .bg(theme.card_bg())
        .border_1()
        .border_color(theme.card_border())
        .shadow(theme.card_shadow())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .active(|s| s.opacity(0.84))
        .tooltip(move |_window, cx| {
            let t = tip.clone();
            cx.new(|_| TooltipView::new(t, tip_colors)).into()
        })
        .on_mouse_down(MouseButton::Left, handler)
        .child(svg_icon(icon_path, 16.0, theme.text_muted))
}

/// Paper-elevated square refresh button with spinning feedback while loading.
pub fn render_header_refresh_button<F>(
    id: impl Into<SharedString>,
    tooltip_text: impl Into<String>,
    loading: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let tip = tooltip_text.into();
    let tip_colors = theme.tooltip_colors();
    let hover_bg = theme.control_bg();
    div()
        .id(ElementId::Name(id_str.clone()))
        .size(ui_rem(tk::HERO_CTA_H))
        .rounded(ui_rem(tk::RADIUS_CARD))
        .bg(theme.card_bg())
        .border_1()
        .border_color(theme.card_border())
        .shadow(theme.card_shadow())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .active(|s| s.opacity(0.84))
        .tooltip(move |_window, cx| {
            let t = tip.clone();
            cx.new(|_| TooltipView::new(t, tip_colors)).into()
        })
        .on_mouse_down(MouseButton::Left, handler)
        .child(if loading {
            motion::spinning_icon(
                format!("{id_str}-spin"),
                "icons/refresh-cw.svg",
                16.0,
                theme.accent,
                reduce_motion,
            )
        } else {
            svg_icon("icons/refresh-cw.svg", 16.0, theme.text_muted).into_any_element()
        })
}

/// Compact 28x28 latency test icon button with spinning loader while testing.
pub fn render_test_icon_button<F>(
    id: impl Into<SharedString>,
    tooltip_text: impl Into<String>,
    loading: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let tip = tooltip_text.into();
    let tip_colors = theme.tooltip_colors();
    let hover_bg = theme.hover_bg();
    let active_bg = theme.control_selection_bg();
    div()
        .id(ElementId::Name(id_str.clone()))
        .size(ui_rem(tk::CONTROL_H))
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(loading, |el| el.bg(active_bg))
        .when(!loading, |el| {
            el.hover(move |s| s.bg(hover_bg)).active(|s| s.opacity(0.84))
        })
        .tooltip(move |_window, cx| {
            let t = tip.clone();
            cx.new(|_| TooltipView::new(t, tip_colors)).into()
        })
        .on_mouse_down(MouseButton::Left, handler)
        .child(if loading {
            motion::spinning_icon(
                format!("{id_str}-spin"),
                "icons/loader-circle.svg",
                15.0,
                theme.accent,
                reduce_motion,
            )
        } else {
            svg_icon("icons/gauge.svg", 15.0, theme.text_muted).into_any_element()
        })
}

/// Primary accent button with leading icon that spins while `loading` is true.
pub fn render_loading_primary_button<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    loading: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let fg = theme.on_accent_text();
    div()
        .id(ElementId::Name(id_str.clone()))
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .gap(ui_rem(6.0))
        .bg(theme.accent)
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .cursor_pointer()
        .hover(|s| s.opacity(0.90))
        .active(|s| s.opacity(0.78))
        .on_mouse_down(MouseButton::Left, handler)
        .child(if loading {
            motion::spinning_icon(
                format!("{id_str}-spin"),
                "icons/loader-circle.svg",
                13.5,
                fg,
                reduce_motion,
            )
        } else {
            svg_icon(icon_path, 13.5, fg).into_any_element()
        })
        .child(label.into())
}

/// Neutral secondary button with leading icon that spins while `loading` is true.
pub fn render_loading_secondary_button<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    loading: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    div()
        .id(ElementId::Name(id_str.clone()))
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .gap(ui_rem(6.0))
        .bg(theme.control_bg())
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_primary)
        .cursor_pointer()
        .hover(|s| s.bg(theme.control_hover_bg()))
        .active(|s| s.opacity(0.84))
        .on_mouse_down(MouseButton::Left, handler)
        .child(if loading {
            motion::spinning_icon(
                format!("{id_str}-spin"),
                "icons/loader-circle.svg",
                13.5,
                theme.accent,
                reduce_motion,
            )
        } else {
            svg_icon(icon_path, 13.5, theme.text_muted).into_any_element()
        })
        .child(label.into())
}

/// Renders a monospace latency value, pulsing bar while testing, and subtle fade-in on update.
pub fn render_delay_value(
    id_prefix: impl Into<SharedString>,
    delay: Option<u32>,
    is_testing: bool,
    generation: u64,
    reduce_motion: bool,
    theme: &ThemeColors,
) -> AnyElement {
    let prefix: SharedString = id_prefix.into();
    if is_testing {
        return motion::pulsing_bar(
            format!("{prefix}-pulse"),
            32.0,
            10.0,
            theme.accent.opacity(0.42),
            reduce_motion,
        );
    }
    let label = div()
        .font_family(platform::DEFAULT_MONO_FONT)
        .font_weight(FontWeight::MEDIUM)
        .text_size(ui_rem(tk::TEXT_SMALL))
        .text_color(theme.delay_color(delay))
        .flex_shrink_0()
        .child(format_delay(delay));
    if generation > 0 {
        motion::fade_in_value(label, format!("{prefix}-g{generation}"), reduce_motion)
    } else {
        label.into_any_element()
    }
}

/// Text-only button for low-emphasis actions.
pub fn render_text_button<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(ElementId::Name(id.into()))
        .h(ui_rem(tk::CONTROL_H))
        .px_2()
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .text_size(ui_rem(tk::TEXT_BODY))
        .text_color(theme.text_muted)
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover_bg()).text_color(theme.text_primary))
        .active(|s| s.opacity(0.80))
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into())
}

/// Compact 28×28 icon button with adaptive hover tooltip.
pub fn render_icon_button<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    tooltip_text: impl Into<String>,
    active: bool,
    theme: &ThemeColors,
    handler: F,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    render_icon_button_sized(id, icon_path, 15.0, tooltip_text, active, theme, handler)
}

/// Compact 28×28 icon button with custom icon size and adaptive hover tooltip.
pub fn render_icon_button_sized<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    icon_size: f32,
    tooltip_text: impl Into<String>,
    active: bool,
    theme: &ThemeColors,
    handler: F,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let tip = tooltip_text.into();
    let tip_colors = theme.tooltip_colors();
    let hover_bg = theme.hover_bg();
    let active_bg = theme.control_selection_bg();
    div()
        .id(ElementId::Name(id.into()))
        .size(ui_rem(tk::CONTROL_H))
        .rounded(ui_rem(tk::RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(active, |el| el.bg(active_bg))
        .when(!active, |el| {
            el.hover(move |s| s.bg(hover_bg)).active(|s| s.opacity(0.80))
        })
        .tooltip(move |_window, cx| {
            let t = tip.clone();
            cx.new(|_| TooltipView::new(t, tip_colors)).into()
        })
        .on_mouse_down(MouseButton::Left, handler)
        .child(svg_icon(
            icon_path,
            icon_size,
            if active { theme.accent } else { theme.text_muted },
        ))
}

pub fn render_control_track(theme: &ThemeColors) -> Div {
    div()
        .h(ui_rem(tk::CONTROL_H))
        .p(ui_rem(tk::TRACK_INSET))
        .rounded(ui_rem(tk::RADIUS))
        .bg(theme.control_bg())
        .flex()
        .items_center()
        .gap(ui_rem(tk::TRACK_INSET))
}

/// Segmented control track with sliding `SlideThumb`.
pub fn render_segmented(
    id: impl Into<SharedString>,
    active: Option<usize>,
    count: usize,
    reduce_motion: bool,
    theme: &ThemeColors,
) -> Div {
    let thumb_id = ElementId::Name(id.into());
    render_control_track(theme)
        .relative()
        .max_w_full()
        .when_some(active, |track, index| {
            track.child(
                SlideThumb::new(
                    thumb_id,
                    index,
                    SlotLayout::Equal { count },
                    div()
                        .size_full()
                        .rounded(ui_rem(tk::RADIUS_INNER))
                        .bg(theme.segmented_thumb_bg())
                        .border_1()
                        .border_color(theme.thumb_border())
                        .shadow(theme.thumb_shadow()),
                )
                .inset(tk::TRACK_INSET)
                .gap(tk::TRACK_INSET)
                .reduce_motion(reduce_motion),
            )
        })
}

/// One option of a segmented control.
pub fn render_segment<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let base = div()
        .id(ElementId::Name(id.into()))
        .flex_1()
        .h_full()
        .px(ui_rem(10.0))
        .rounded(ui_rem(tk::RADIUS_INNER))
        .text_size(ui_rem(tk::TEXT_BODY))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into());
    if active {
        base.text_color(theme.segmented_thumb_text())
            .font_weight(FontWeight::MEDIUM)
    } else {
        base.text_color(theme.segmented_inactive_text())
            .hover(|s| s.text_color(theme.text_primary))
    }
}

/// One icon+label option of a segmented control.
pub fn render_icon_segment<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let icon_color = if active {
        theme.accent
    } else {
        theme.segmented_inactive_text()
    };
    let base = div()
        .id(ElementId::Name(id.into()))
        .flex_1()
        .h_full()
        .px(ui_rem(10.0))
        .rounded(ui_rem(tk::RADIUS_INNER))
        .text_size(ui_rem(tk::TEXT_BODY))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .gap(ui_rem(5.0))
        .whitespace_nowrap()
        .on_mouse_down(MouseButton::Left, handler)
        .child(svg_icon(icon_path, 13.0, icon_color))
        .child(label.into());
    if active {
        base.text_color(theme.segmented_thumb_text())
            .font_weight(FontWeight::MEDIUM)
    } else {
        base.text_color(theme.segmented_inactive_text())
            .hover(|s| s.text_color(theme.text_primary))
    }
}

/// 36×20 iOS-style toggle with sliding white thumb (`SlideThumb`).
pub fn render_ios_toggle<F>(
    id: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    render_toggle(id, active, disabled, false, reduce_motion, theme, handler)
}

/// Keep the thumb and track mounted while the backend confirms the change.
pub fn render_pending_toggle<F>(
    id: impl Into<SharedString>,
    confirmed: bool,
    busy: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let target = if busy { !confirmed } else { confirmed };
    render_toggle(id, target, false, busy, reduce_motion, theme, handler)
}

fn render_toggle<F>(
    id: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    busy: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let thumb_id: SharedString = format!("{id_str}-thumb").into();
    let track_bg = if active {
        theme.accent
    } else {
        theme.control_hover_bg()
    };
    div()
        .id(ElementId::Name(id_str.clone()))
        .debug_selector(|| id_str.to_string())
        .w(ui_rem(36.0))
        .h(ui_rem(20.0))
        .p(ui_rem(2.0))
        .rounded_full()
        .overflow_hidden()
        .relative()
        .when(disabled, |el| el.opacity(0.45))
        .when(!disabled && !busy, |el| {
            el.cursor_pointer().on_mouse_down(MouseButton::Left, handler)
        })
        .child(motion::animated_bg(
            format!("{id_str}-track"),
            track_bg,
            None,
            999.0,
            reduce_motion,
        ))
        .child(
            SlideThumb::new(
                ElementId::Name(thumb_id),
                usize::from(active),
                SlotLayout::Row { width: 16.0 },
                div()
                    .debug_selector(|| format!("{id_str}-thumb"))
                    .size_full()
                    .rounded_full()
                    .bg(rgb(0xffffff))
                    .shadow_sm()
                    .when(busy, |thumb| {
                        thumb.flex().items_center().justify_center().child(motion::spinning_icon(
                            format!("{id_str}-spin"),
                            "icons/loader-circle.svg",
                            12.0,
                            theme.accent,
                            reduce_motion,
                        ))
                    }),
            )
            .inset(2.0)
            .reduce_motion(reduce_motion),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModePreview {
    Auto,
    Light,
    Dark,
}

fn render_window_sketch(colors: &ThemeColors, radius: f32) -> Div {
    let line = |w: f32, c: Hsla| div().w(ui_rem(w)).h(ui_rem(3.0)).rounded_full().bg(c);
    div()
        .size_full()
        .rounded(ui_rem(radius))
        .bg(colors.bg)
        .flex()
        .flex_col()
        .child(
            div()
                .h(ui_rem(12.0))
                .px(ui_rem(6.0))
                .rounded_t(ui_rem(radius))
                .flex()
                .items_center()
                .gap(ui_rem(3.0))
                .bg(colors.surface)
                .child(div().size(ui_rem(4.0)).rounded_full().bg(rgb(0xff5f57)))
                .child(div().size(ui_rem(4.0)).rounded_full().bg(rgb(0xfebc2e)))
                .child(div().size(ui_rem(4.0)).rounded_full().bg(rgb(0x28c840))),
        )
        .child(
            div()
                .flex_1()
                .p(ui_rem(8.0))
                .flex()
                .flex_col()
                .gap(ui_rem(5.0))
                .child(line(36.0, colors.accent))
                .child(line(56.0, colors.text_primary.opacity(0.55)))
                .child(line(44.0, colors.text_primary.opacity(0.35)))
                .child(line(30.0, colors.text_primary.opacity(0.35))),
        )
}

#[allow(clippy::too_many_arguments)]
pub fn render_mode_preview<F>(
    id: &'static str,
    label: &'static str,
    mode: ModePreview,
    palette: &str,
    custom_theme: &CustomThemePreferences,
    active: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let light = ThemeColors::resolve(palette, false, custom_theme);
    let dark = ThemeColors::resolve(palette, true, custom_theme);
    let r = tk::RADIUS_CARD - 2.0;
    let picture = match mode {
        ModePreview::Light => render_window_sketch(&light, r),
        ModePreview::Dark => render_window_sketch(&dark, r),
        ModePreview::Auto => div()
            .size_full()
            .relative()
            .child(render_window_sketch(&light, r))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(relative(0.5))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right_0()
                            .w(ui_rem(104.0))
                            .child(render_window_sketch(&dark, r)),
                    ),
            ),
    };
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap_1p5()
        .cursor_pointer()
        .active(|s| s.opacity(0.84))
        .on_mouse_down(MouseButton::Left, handler)
        .child(
            div()
                .w(ui_rem(112.0))
                .h(ui_rem(72.0))
                .p(ui_rem(2.0))
                .rounded(ui_rem(tk::RADIUS_CARD + 2.0))
                .border_2()
                .border_color(if active {
                    theme.accent
                } else {
                    transparent_black()
                })
                .child(
                    div()
                        .size_full()
                        .relative()
                        .child(picture)
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(ui_rem(r))
                                .border_1()
                                .border_color(theme.text_primary.opacity(0.14)),
                        ),
                ),
        )
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_BODY))
                .text_color(if active {
                    theme.text_primary
                } else {
                    theme.text_muted
                })
                .when(active, |el| el.font_weight(FontWeight::MEDIUM))
                .child(label),
        )
}

pub fn render_palette_card<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    colors: &ThemeColors,
    is_custom: bool,
    selected: bool,
    theme: &ThemeColors,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let swatches = div()
        .flex()
        .items_center()
        .gap(ui_rem(4.0))
        .child(
            div()
                .size(ui_rem(10.0))
                .rounded_sm()
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border),
        )
        .when(is_custom, |row| {
            row.children(
                [colors.chart_upload, colors.chart_download]
                    .map(|c| div().size(ui_rem(8.0)).rounded_full().bg(c)),
            )
        })
        .child(div().w(ui_rem(22.0)).h(ui_rem(4.0)).rounded_sm().bg(colors.accent));

    div()
        .id(ElementId::Name(id.into()))
        .min_w(ui_rem(0.0))
        .p(ui_rem(12.0))
        .rounded(ui_rem(tk::RADIUS_CARD))
        .border_2()
        .border_color(if selected {
            theme.accent
        } else {
            theme.hairline()
        })
        .bg(colors.bg)
        .text_color(colors.text_primary)
        .cursor_pointer()
        .active(|s| s.opacity(0.84))
        .on_mouse_down(MouseButton::Left, handler)
        .flex()
        .flex_col()
        .justify_between()
        .gap(ui_rem(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(ui_rem(15.0))
                        .font_weight(FontWeight::BOLD)
                        .child("Aa"),
                )
                .child(swatches),
        )
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .child(label.into()),
        )
}

/// ZMark-style interface zoom stepper inside a single `control_bg` track.
pub fn render_zoom_stepper(
    zoom: f32,
    i18n: &'static I18nStrings,
    theme: &ThemeColors,
    on_set_zoom: Arc<dyn Fn(f32, &mut Window, &mut App)>,
) -> impl IntoElement {
    let pct = (zoom * 100.0).round() as i32;
    let can_out = zoom > 0.805;
    let can_in = zoom < 1.495;
    let cb_out = on_set_zoom.clone();
    let cb_reset = on_set_zoom.clone();
    let cb_in = on_set_zoom;
    let tip_colors = theme.tooltip_colors();

    render_control_track(theme)
        .child(with_tooltip(
            div()
                .id("zoom-out-btn")
                .h_full()
                .px(ui_rem(8.0))
                .rounded(ui_rem(tk::RADIUS_INNER))
                .flex()
                .items_center()
                .justify_center()
                .when(can_out, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(theme.control_hover_bg()))
                        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                            cb_out((zoom - 0.1).max(0.8), w, cx);
                        })
                })
                .when(!can_out, |el| el.opacity(0.4))
                .child(svg_icon("icons/minus.svg", 13.0, theme.text_primary)),
            i18n.settings_zoom_out_tip,
            None,
            tip_colors,
        ))
        .child(with_tooltip(
            div()
                .id("zoom-reset-btn")
                .h_full()
                .px(ui_rem(8.0))
                .rounded(ui_rem(tk::RADIUS_INNER))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme.control_hover_bg()))
                .font_family(platform::DEFAULT_MONO_FONT)
                .text_size(ui_rem(tk::TEXT_BODY))
                .text_color(theme.text_primary)
                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    cb_reset(1.0, w, cx);
                })
                .child(format!("{pct}%")),
            i18n.settings_zoom_reset_tip,
            None,
            tip_colors,
        ))
        .child(with_tooltip(
            div()
                .id("zoom-in-btn")
                .h_full()
                .px(ui_rem(8.0))
                .rounded(ui_rem(tk::RADIUS_INNER))
                .flex()
                .items_center()
                .justify_center()
                .when(can_in, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(theme.control_hover_bg()))
                        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                            cb_in((zoom + 0.1).min(1.5), w, cx);
                        })
                })
                .when(!can_in, |el| el.opacity(0.4))
                .child(svg_icon("icons/plus.svg", 13.0, theme.text_primary)),
            i18n.settings_zoom_in_tip,
            None,
            tip_colors,
        ))
}

/// Single-column radio list card with `hairline()` dividers and `accent` checkmark.
pub fn render_radio_list<F>(
    items: Vec<(SharedString, SharedString, bool, F)>,
    theme: &ThemeColors,
) -> impl IntoElement
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let count = items.len();
    div()
        .flex()
        .flex_col()
        .px(ui_rem(tk::CARD_PX))
        .rounded(ui_rem(tk::RADIUS_CARD))
        .bg(theme.card_bg())
        .border_1()
        .border_color(theme.card_border())
        .shadow(theme.card_shadow())
        .children(items.into_iter().enumerate().map(|(i, (id, label, selected, handler))| {
            div()
                .id(ElementId::Name(id))
                .h(ui_rem(40.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .when(i + 1 < count, |el| el.border_b_1().border_color(theme.hairline()))
                .on_mouse_down(MouseButton::Left, handler)
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_LABEL))
                        .font_weight(if selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(theme.text_primary)
                        .child(label),
                )
                .when(selected, |el| {
                    el.child(svg_icon("icons/check.svg", 15.0, theme.accent))
                })
        }))
}

/// Top page header with a single-line title, draggable spacer, and optional right action.
pub fn render_page_header(
    title: impl Into<SharedString>,
    trailing: Option<AnyElement>,
    theme: &ThemeColors,
) -> impl IntoElement {
    div()
        .w_full()
        .pb(ui_rem(4.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(ui_rem(12.0))
        .child(
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_size(ui_rem(tk::TEXT_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(title.into()),
        )
        .child(
            div()
                .id("page-header-drag-spacer")
                .flex_1()
                .h(ui_rem(28.0))
                .on_mouse_down(MouseButton::Left, |_, window, _| {
                    window.start_window_move();
                }),
        )
        .when_some(trailing, |el, right| el.child(right))
}

/// Paper-elevated bento card container matching `design-system.md`.
pub fn render_bento_card(theme: &ThemeColors) -> Div {
    card(theme)
}

/// Proportional multi-segment horizontal progress bar.
pub fn render_progress_bar(
    segments: &[(f32, Hsla)],
    height_px: f32,
    theme: &ThemeColors,
) -> impl IntoElement {
    div()
        .w_full()
        .h(ui_rem(height_px))
        .rounded_full()
        .bg(theme.control_bg())
        .overflow_hidden()
        .flex()
        .children(segments.iter().filter(|(r, _)| *r > 0.0).map(|(ratio, color)| {
            let clamped = ratio.clamp(0.0, 1.0);
            div().h_full().w(relative(clamped)).bg(*color)
        }))
}

/// Centered soft icon badge + muted label empty state.
pub fn render_empty_state(
    icon_path: &'static str,
    message: impl Into<SharedString>,
    theme: &ThemeColors,
) -> impl IntoElement {
    div()
        .w_full()
        .flex_1()
        .py(ui_rem(28.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(ui_rem(10.0))
        .child(
            div()
                .size(ui_rem(44.0))
                .rounded(ui_rem(14.0))
                .bg(theme.control_bg())
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icon_path, 20.0, theme.text_muted)),
        )
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .child(message.into()),
        )
}

/// Palette helper to build a `ThemeColors` preview for a palette ID.
pub fn palette_preview_theme(
    palette_id: &str,
    is_dark: bool,
    custom: &CustomThemePreferences,
) -> ThemeColors {
    let spec = PaletteSpec::resolve_with_custom(palette_id, is_dark, custom);
    ThemeColors::from_spec(spec)
}

/// Inset rounded-full accent capsule bar for selected proxy items.
pub fn render_selection_bar(height_px: f32, theme: &ThemeColors) -> Div {
    div()
        .w(px(2.5))
        .h(ui_rem(height_px))
        .ml(ui_rem(5.0))
        .rounded_full()
        .flex_shrink_0()
        .bg(theme.accent)
}

/// Replaces leading auto-select / shuffle emojis with monochrome `gpui-kit-assets` SVG paths
/// while leaving country flags and normal names untouched.
pub fn split_node_emoji_icon(name: &str) -> (Option<&'static str>, &str) {
    let trimmed = name.trim_start();
    if let Some(rest) = trimmed
        .strip_prefix("♻️")
        .or_else(|| trimmed.strip_prefix('♻'))
    {
        return (Some("icons/sparkles.svg"), rest.trim_start());
    }
    if let Some(rest) = trimmed
        .strip_prefix('🔄')
        .or_else(|| trimmed.strip_prefix('🔀'))
    {
        return (Some("icons/shuffle.svg"), rest.trim_start());
    }
    (None, name)
}

/// Renders a proxy node name with an optional unified monochrome icon replacing leading emojis.
pub fn render_node_label(
    name: &str,
    size_px: f32,
    weight: FontWeight,
    text_color: Hsla,
    icon_color: Hsla,
) -> Div {
    let (icon_path, display_name) = split_node_emoji_icon(name);
    let label_owned = display_name.to_string();
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(ui_rem(5.0))
        .when_some(icon_path, |el, path| {
            el.child(svg_icon(path, 13.0, icon_color))
        })
        .child(
            div()
                .min_w_0()
                .text_size(ui_rem(size_px))
                .font_weight(weight)
                .text_color(text_color)
                .truncate()
                .child(label_owned),
        )
}

/// Unused-safe reference to `I18nStrings` for callers.
#[allow(dead_code)]
fn _i18n_marker(_: &I18nStrings) {}

#[cfg(test)]
mod tests {
    use super::split_node_emoji_icon;

    #[test]
    fn split_node_emoji_icon_replaces_auto_select_and_preserves_flags() {
        assert_eq!(
            split_node_emoji_icon("♻️ 自动选择"),
            (Some("icons/sparkles.svg"), "自动选择")
        );
        assert_eq!(
            split_node_emoji_icon("♻ 自动选择"),
            (Some("icons/sparkles.svg"), "自动选择")
        );
        assert_eq!(
            split_node_emoji_icon("🔀 负载均衡"),
            (Some("icons/shuffle.svg"), "负载均衡")
        );
        assert_eq!(
            split_node_emoji_icon("🇯🇵 日本节点"),
            (None, "🇯🇵 日本节点")
        );
    }
}
