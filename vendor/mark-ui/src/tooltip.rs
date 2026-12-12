use gpui::prelude::*;
use gpui::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TooltipColors {
    pub bg: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub subtitle: Hsla,
}

use crate::ui_rem;

/// Shared, soft theme-adaptive hover tooltip card ported from ZMark.
#[derive(Clone)]
pub struct TooltipView {
    pub text: String,
    pub subtitle: Option<String>,
    pub colors: TooltipColors,
}

impl TooltipView {
    pub fn new(text: impl Into<String>, colors: TooltipColors) -> Self {
        Self {
            text: text.into(),
            subtitle: None,
            colors,
        }
    }

    pub fn with_subtitle(
        text: impl Into<String>,
        subtitle: Option<String>,
        colors: TooltipColors,
    ) -> Self {
        Self {
            text: text.into(),
            subtitle,
            colors,
        }
    }
}

/// Attaches a themed hover tooltip (title + optional subtitle) to any stateful interactive element.
pub fn with_tooltip<E: StatefulInteractiveElement>(
    el: E,
    text: impl Into<String>,
    subtitle: Option<String>,
    colors: TooltipColors,
) -> E {
    let title = text.into();
    el.tooltip(move |_w, cx| {
        let t = title.clone();
        let s = subtitle.clone();
        cx.new(|_| TooltipView::with_subtitle(t, s, colors)).into()
    })
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py(ui_rem(3.))
            .rounded(ui_rem(5.))
            .bg(self.colors.bg)
            .border_1()
            .border_color(self.colors.border)
            .font_family(".SystemUIFont")
            .shadow_sm()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .text_size(ui_rem(11.))
                    .text_color(self.colors.text)
                    .child(self.text.clone()),
            )
            .when_some(self.subtitle.clone(), |el, sub| {
                el.child(
                    div()
                        .text_size(ui_rem(10.))
                        .text_color(self.colors.subtitle)
                        .child(sub),
                )
            })
    }
}
