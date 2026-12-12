use gpui::*;
use tokens as tk;
pub mod controls;
pub mod motion;
pub mod slide_thumb;
pub mod tokens;
pub fn ui_rem(at_default_zoom: f32) -> gpui::Rems {
    gpui::rems(at_default_zoom / tk::BASE_REM_SIZE)
}
pub fn ui_px(at_default_zoom: f32, window: &gpui::Window) -> gpui::Pixels {
    ui_rem(at_default_zoom).to_pixels(window.rem_size())
}
pub fn svg_icon(path: &'static str, size_px: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(path)
        .size(ui_rem(size_px))
        .text_color(color)
        .flex_shrink_0()
}
pub trait Theme {
    fn hover_bg(&self) -> Hsla {
        self.control_hover_bg()
    }
    fn accent(&self) -> gpui::Hsla;
    fn card_bg(&self) -> gpui::Hsla;
    fn card_border(&self) -> gpui::Hsla;
    fn card_shadow(&self) -> Vec<gpui::BoxShadow>;
    fn control_bg(&self) -> gpui::Hsla;
    fn control_hover_bg(&self) -> gpui::Hsla;
    fn danger(&self) -> gpui::Hsla;
    fn destructive_text(&self) -> gpui::Hsla;
    fn hairline(&self) -> gpui::Hsla;
    fn on_accent_text(&self) -> gpui::Hsla;
    fn segmented_inactive_text(&self) -> gpui::Hsla;
    fn segmented_thumb_bg(&self) -> gpui::Hsla;
    fn segmented_thumb_text(&self) -> gpui::Hsla;
    fn text_muted(&self) -> gpui::Hsla;
    fn text_primary(&self) -> gpui::Hsla;
    fn thumb_border(&self) -> gpui::Hsla;
    fn thumb_shadow(&self) -> Vec<gpui::BoxShadow>;
}
pub mod tooltip;
