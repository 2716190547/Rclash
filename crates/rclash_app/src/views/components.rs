use gpui::prelude::*;
use gpui::*;
pub use mark_ui::controls::*;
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

use crate::views::{motion, svg_icon, ui_rem, with_tooltip, TooltipView};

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

/// Keep installation distinct from the neighboring dashboard refresh action.
pub(crate) fn render_install_update_button(
    entity: &Entity<AppStore>,
    version: &str,
    compact: bool,
    theme: &ThemeColors,
    t: &'static I18nStrings,
) -> Stateful<Div> {
    let store = entity.clone();
    let ink = theme.selection_text();
    let button = div()
        .id("install-app-update")
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .h(ui_rem(tk::CONTROL_H))
        .rounded(ui_rem(tk::RADIUS))
        .bg(theme.control_selection_bg())
        .text_color(ink)
        .cursor_pointer()
        .hover(|s| s.opacity(0.90))
        .active(|s| s.opacity(0.84))
        .on_click(move |_, _, cx| store.update(cx, |s, cx| s.install_update(cx)))
        .child(svg_icon("icons/download.svg", tk::TEXT_NAV, ink))
        .when(compact, |el| el.w(ui_rem(tk::CONTROL_H)))
        .when(!compact, |el| {
            el.px(ui_rem(tk::CONTROL_PX))
                .gap(ui_rem(tk::TITLE_GAP))
                .text_size(ui_rem(tk::TEXT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .child(t.update_install)
        });
    with_tooltip(
        button,
        t.update_install_tip.replace("{}", version),
        None,
        theme.tooltip_colors(),
    )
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
        .size(ui_rem(tk::CONTROL_H))
        .rounded(ui_rem(tk::RADIUS))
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
            el.hover(move |s| s.bg(hover_bg))
                .active(|s| s.opacity(0.84))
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
    render_delay_label(
        id_prefix,
        delay,
        is_testing,
        generation,
        reduce_motion,
        theme.delay_color(delay),
        tk::TEXT_SMALL,
        theme.accent,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_delay_label(
    id_prefix: impl Into<SharedString>,
    delay: Option<u32>,
    is_testing: bool,
    generation: u64,
    reduce_motion: bool,
    color: Hsla,
    size: f32,
    accent: Hsla,
) -> AnyElement {
    let prefix: SharedString = id_prefix.into();
    if is_testing {
        return motion::pulsing_bar(
            format!("{prefix}-pulse"),
            32.0,
            10.0,
            accent.opacity(0.42),
            reduce_motion,
        );
    }
    let label = div()
        .font_family(platform::DEFAULT_MONO_FONT)
        .font_weight(FontWeight::MEDIUM)
        .text_size(ui_rem(size))
        .text_color(color)
        .flex_shrink_0()
        .child(format_delay(delay));
    if generation > 0 {
        motion::fade_in_value(label, format!("{prefix}-g{generation}"), reduce_motion)
    } else {
        label.into_any_element()
    }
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
            el.hover(move |s| s.bg(hover_bg))
                .active(|s| s.opacity(0.80))
        })
        .tooltip(move |_window, cx| {
            let t = tip.clone();
            cx.new(|_| TooltipView::new(t, tip_colors)).into()
        })
        .on_mouse_down(MouseButton::Left, handler)
        .child(svg_icon(
            icon_path,
            icon_size,
            if active {
                theme.accent
            } else {
                theme.text_muted
            },
        ))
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
        .child(
            div()
                .w(ui_rem(22.0))
                .h(ui_rem(4.0))
                .rounded_sm()
                .bg(colors.accent),
        );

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

/// Top page header with a single-line title, draggable spacer, and optional right action.
pub fn render_page_header(
    title: impl Into<SharedString>,
    trailing: Option<AnyElement>,
    theme: &ThemeColors,
) -> impl IntoElement {
    render_page_header_sized(title, trailing, theme, tk::TEXT_TITLE)
}

pub fn render_page_header_sized(
    title: impl Into<SharedString>,
    trailing: Option<AnyElement>,
    theme: &ThemeColors,
    title_size: f32,
) -> impl IntoElement {
    div()
        .w_full()
        .pb(ui_rem(tk::GAP_INLINE))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(ui_rem(tk::GAP_TOOLBAR))
        .child(
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_size(ui_rem(title_size))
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
        assert_eq!(split_node_emoji_icon("🇯🇵 日本节点"), (None, "🇯🇵 日本节点"));
    }
}
