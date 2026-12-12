pub mod components;
pub mod connections;
pub mod home;
pub mod logs;
pub mod motion;
pub mod profiles;
pub mod proxies;
pub mod rules;
pub mod settings;
pub mod shell;
pub mod slide_thumb;
pub mod tooltip;
pub mod traffic_chart;

pub use tooltip::{with_tooltip, TooltipView};

use gpui::prelude::*;
use gpui::*;

use crate::theme::ThemeColors;
use crate::tokens as tk;

/// Convert a design dimension in logical pixels at 100% to a scalable length.
pub fn ui_rem(at_default_zoom: f32) -> gpui::Rems {
    gpui::rems(at_default_zoom / tk::BASE_REM_SIZE)
}

pub fn ui_px(at_default_zoom: f32, window: &gpui::Window) -> gpui::Pixels {
    ui_rem(at_default_zoom).to_pixels(window.rem_size())
}

/// Renders a paper-elevated card container following `design-system.md`.
pub fn card(theme: &ThemeColors) -> Div {
    div()
        .bg(theme.card_bg())
        .border_1()
        .border_color(theme.card_border())
        .rounded(ui_rem(tk::RADIUS_CARD))
        .shadow(theme.card_shadow())
        .p(ui_rem(tk::CARD_PX))
}

/// Renders a compact capsule badge with `text_small` typography.
pub fn pill(bg: Hsla, fg: Hsla, text: impl Into<SharedString>) -> Div {
    div()
        .px(ui_rem(7.0))
        .py(ui_rem(2.0))
        .rounded(ui_rem(tk::RADIUS_INNER))
        .bg(bg)
        .text_color(fg)
        .text_size(ui_rem(tk::TEXT_SMALL))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

/// Renders an icon from `gpui-kit-assets` (e.g. `"icons/house.svg"`).
pub fn svg_icon(path: &'static str, size_px: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(path)
        .size(ui_rem(size_px))
        .text_color(color)
        .flex_shrink_0()
}
