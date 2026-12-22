pub mod components;
mod connection_mark;
mod connection_orbit;
pub mod connections;
pub mod home;
pub mod logs;
pub use mark_ui::{motion, slide_thumb, svg_icon, ui_px, ui_rem};
pub mod profiles;
pub mod proxies;
pub mod rules;
pub mod settings;
pub mod shell;

pub use mark_ui::{
    controls::{card, pill},
    tooltip,
};
pub mod traffic_chart;

pub use tooltip::{with_tooltip, TooltipView};

use crate::tokens as tk;

/// Use the space left after navigation and zoom for every page breakpoint.
#[derive(Clone, Copy)]
pub struct PageLayout {
    pub content_w: f32,
    pub width: f32,
    pub narrow: bool,
    pub pad: f32,
    pub card_px: f32,
    pub section_gap: f32,
}

impl PageLayout {
    pub fn new(content_w: f32, zoom: f32) -> Self {
        let width = content_w / zoom;
        let narrow = width < tk::NARROW_PAGE_W;
        Self {
            content_w,
            width,
            narrow,
            pad: if narrow {
                tk::NARROW_CONTENT_PAD
            } else {
                tk::CONTENT_PAD
            },
            card_px: if narrow {
                tk::NARROW_CARD_PX
            } else {
                tk::CARD_PX
            },
            section_gap: if narrow {
                tk::NARROW_SECTION_GAP
            } else {
                tk::SECTION_GAP
            },
        }
    }

    fn card(self, theme: &crate::theme::ThemeColors) -> gpui::Div {
        use gpui::Styled;
        card(theme).px(ui_rem(self.card_px))
    }

    fn fit_segment(
        self,
        segment: gpui::Stateful<gpui::Div>,
        label: impl Into<String>,
        theme: &crate::theme::ThemeColors,
    ) -> gpui::Stateful<gpui::Div> {
        use gpui::prelude::*;
        if !self.narrow {
            return segment;
        }
        with_tooltip(
            segment
                .min_w_0()
                .px(ui_rem(tk::GAP_INLINE))
                .overflow_hidden(),
            label,
            None,
            theme.tooltip_colors(),
        )
    }
}
