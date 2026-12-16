use crate::{
    motion,
    slide_thumb::{SlideThumb, SlotLayout},
    svg_icon, tokens as tk, ui_rem, Theme,
};
use gpui::{prelude::*, *};
pub fn render_section_title(text: impl Into<SharedString>, theme: &impl Theme) -> impl IntoElement {
    div()
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text_muted())
        .child(text.into())
}

pub fn render_help_text(text: impl Into<SharedString>, theme: &impl Theme) -> impl IntoElement {
    div()
        .text_size(ui_rem(tk::TEXT_BODY))
        .text_color(theme.text_muted())
        .child(text.into())
}

pub fn render_section(
    title: Option<SharedString>,
    body: impl IntoElement,
    theme: &impl Theme,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::TITLE_GAP))
        .when_some(title, |el, title| {
            el.child(render_section_title(title, theme))
        })
        .child(body)
}

/// One settings row: label (+ optional description) on the left, a control on the right.
pub fn render_setting_row(
    label: impl Into<SharedString>,
    desc: Option<SharedString>,
    trailing: impl IntoElement,
    theme: &impl Theme,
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
                        .text_color(theme.text_primary())
                        .child(label.into()),
                )
                .when_some(desc, |el, desc| {
                    el.child(
                        div()
                            .text_size(ui_rem(tk::TEXT_BODY))
                            .text_color(theme.text_muted())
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
    theme: &impl Theme,
) -> impl IntoElement {
    render_setting_group_with_padding(title, rows, theme, tk::CARD_PX)
}

/// A settings group with the same horizontal inset as the surrounding page cards.
pub fn render_setting_group_with_padding(
    title: Option<SharedString>,
    rows: Vec<AnyElement>,
    theme: &impl Theme,
    padding_x: f32,
) -> impl IntoElement {
    let count = rows.len();
    render_section(
        title,
        card(theme)
            .py_0()
            .px(ui_rem(padding_x))
            .flex()
            .flex_col()
            .children(rows.into_iter().enumerate().map(|(i, row)| {
                div()
                    .when(i + 1 < count, |el| {
                        el.border_b_1().border_color(theme.hairline())
                    })
                    .child(row)
            })),
        theme,
    )
}

/// Neutral button: filled, no outline, fixed control height.
pub fn render_secondary_button<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    theme: &impl Theme,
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
        .text_color(theme.text_primary())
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
    theme: &impl Theme,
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
        .bg(theme.accent())
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.on_accent_text())
        .cursor_pointer()
        .hover(|s| s.opacity(0.90))
        .active(|s| s.opacity(0.78))
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into())
}

// Rotate only the plate. The glyph, hit target and keyboard focus stay upright.
fn turning_plate(progress: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let half = tk::HERO_ACTION_SIZE / 2.;
            let radius = tk::HERO_ACTION_RADIUS + (half - tk::HERO_ACTION_RADIUS) * progress;
            let edge = half - radius;
            let tangent = edge + 0.552_284_8 * radius;
            let mut path = PathBuilder::fill();
            path.move_to(point(px(-edge), px(-half)));
            for (x, y) in [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)] {
                let p = |a: f32, b: f32| point(px(a * x - b * y), px(a * y + b * x));
                path.line_to(p(edge, -half));
                path.cubic_bezier_to(p(half, -edge), p(tangent, -half), p(half, -tangent));
            }
            path.close();
            // Let the corners soften just before the turn picks up speed.
            let turn = progress * progress * (2. - progress);
            path.rotate(turn * 90.);
            // Compensate for the wider diagonal partway through the turn.
            let angle = progress * std::f32::consts::PI;
            let pulse = 1. - 0.095 * angle.sin() - 0.022 * (2. * angle).sin();
            path.scale(f32::from(bounds.size.width) / tk::HERO_ACTION_SIZE * pulse);
            path.translate(bounds.center());
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn play_pause_glyph(pause: f32, color: Hsla) -> impl IntoElement {
    // Let the plate lead and settle last in either direction.
    let t = motion::smoothstep(0.10, 0.90, pause);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // Split the 28 × 28 play outline at x = 14. Each half opens into
            // one pause bar. Only the upper anchors are needed by symmetry.
            let unit = bounds.size.width / 28.;
            let center = bounds.center();
            let mix = |a: f32, b: f32| unit * (a + (b - a) * t - 14.);
            let p = |x, y, u, v| point(mix(x, u), mix(y, v));
            let join = 3.5 + (14. - 9.4) * (12. - 3.5) / (24.5 - 9.4);
            let left = [
                p(6., 5.4, 4., 5.),
                p(6., 1.6, 4., 3.),
                p(9.4, 3.5, 6., 3.),
                p(14., join, 9., 3.),
                p(14., join, 11., 3.),
                p(14., join, 11., 5.),
            ];
            let right = [
                p(14., join, 17., 5.),
                p(14., join, 17., 3.),
                p(14., join, 19., 3.),
                p(24.5, 12., 22., 3.),
                p(26., 13., 24., 3.),
                p(26., 14., 24., 5.),
            ];
            // Fill both contours together so the shared edge leaves no seam.
            let mut path = PathBuilder::fill();
            let mirror = |p: Point<Pixels>| point(p.x, -p.y);
            for [a, ab, b, c, cd, d] in [left, right] {
                path.move_to(a);
                path.curve_to(b, ab);
                path.line_to(c);
                path.curve_to(d, cd);
                path.line_to(mirror(d));
                path.curve_to(mirror(c), mirror(cd));
                path.line_to(mirror(b));
                path.curve_to(mirror(a), mirror(ab));
                path.close();
            }
            path.translate(center);
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(ui_rem(tk::HERO_ACTION_ICON))
}

/// The plate starts moving on request, the glyph on connection. Only the
/// pending interval between them shows the outer arc.
pub fn render_play_pause_button<F>(
    id: impl Into<SharedString>,
    roundness: f32,
    pause: f32,
    disabled: bool,
    reduce_motion: bool,
    theme: &impl Theme,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    const ARC: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
        <path d="M54 32 A22 22 0 1 1 32 10" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
    </svg>"#;
    let id = id.into();
    let color = theme.on_accent_text();
    let loading = (roundness - pause).max(0.);
    let radius =
        tk::HERO_ACTION_RADIUS + (tk::HERO_ACTION_SIZE / 2. - tk::HERO_ACTION_RADIUS) * roundness;
    div()
        .id(ElementId::Name(id))
        .size(ui_rem(tk::HERO_ACTION_SIZE))
        .flex_shrink_0()
        .relative()
        .rounded(ui_rem(radius))
        .shadow(theme.card_shadow())
        .when(roundness <= 0. || roundness >= 1., |el| {
            el.bg(theme.accent())
        })
        .when(roundness > 0. && roundness < 1., |el| {
            el.child(turning_plate(roundness, theme.accent()))
        })
        .flex()
        .items_center()
        .justify_center()
        .when(disabled, |el| el.cursor_default())
        .when(!disabled, |el| {
            el.focusable()
                .tab_stop(true)
                .focus_visible(|s| s.border_2().border_color(color))
                .cursor_pointer()
                .hover(|s| s.opacity(0.95))
                .active(|s| s.opacity(0.89))
                .on_click(handler)
        })
        .child(play_pause_glyph(pause, color))
        .when(loading > 0., |el| {
            el.child(
                svg()
                    .data(ARC)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .text_color(color.opacity(loading))
                    .when(!reduce_motion, |arc| {
                        arc.with_timed_transformation(TimedTransformation::rotation(
                            std::time::Duration::from_millis(1050),
                            Transformation::default(),
                        ))
                    }),
            )
        })
}

/// Restrained paper-surface outline button with optional leading icon.
pub fn render_outline_button<F>(
    id: impl Into<SharedString>,
    icon_path: Option<&'static str>,
    label: impl Into<SharedString>,
    theme: &impl Theme,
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
        .text_color(theme.text_primary())
        .cursor_pointer()
        .hover(|s| s.bg(theme.control_bg()))
        .active(|s| s.opacity(0.84))
        .on_mouse_down(MouseButton::Left, handler)
        .when_some(icon_path, |el, path| {
            el.child(svg_icon(path, 13.0, theme.text_muted()))
        })
        .child(label.into())
}

/// Destructive soft button: tinted red fill, fixed control height.
pub fn render_destructive_button<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    theme: &impl Theme,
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
        .bg(theme.danger().opacity(0.14))
        .hover(|s| s.bg(theme.danger().opacity(0.22)))
        .active(|s| s.opacity(0.84))
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.destructive_text())
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into())
}
pub fn render_control_track(theme: &impl Theme) -> Div {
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
    theme: &impl Theme,
) -> Div {
    let thumb_id = ElementId::Name(id.into());
    render_control_track(theme)
        .relative()
        .max_w_full()
        .when_some(active.filter(|i| *i < count), |track, index| {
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
    theme: &impl Theme,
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
            .hover(|s| s.text_color(theme.text_primary()))
    }
}

/// One icon+label option of a segmented control.
pub fn render_icon_segment<F>(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    theme: &impl Theme,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let icon_color = if active {
        theme.accent()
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
            .hover(|s| s.text_color(theme.text_primary()))
    }
}

/// 36×20 iOS-style toggle with sliding white thumb (`SlideThumb`).
pub fn render_ios_toggle<F>(
    id: impl Into<SharedString>,
    active: bool,
    disabled: bool,
    reduce_motion: bool,
    theme: &impl Theme,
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
    theme: &impl Theme,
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
    theme: &impl Theme,
    handler: F,
) -> Stateful<Div>
where
    F: Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let thumb_id: SharedString = format!("{id_str}-thumb").into();
    let track_bg = if active {
        theme.accent()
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
            el.cursor_pointer()
                .on_mouse_down(MouseButton::Left, handler)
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
                        thumb
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(motion::spinning_icon(
                                format!("{id_str}-spin"),
                                "icons/loader-circle.svg",
                                12.0,
                                theme.accent(),
                                reduce_motion,
                            ))
                    }),
            )
            .inset(2.0)
            .reduce_motion(reduce_motion),
        )
}
/// Single-column radio list card with `hairline()` dividers and `accent` checkmark.
pub fn render_radio_list<F>(
    items: Vec<(SharedString, SharedString, bool, F)>,
    theme: &impl Theme,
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
        .children(
            items
                .into_iter()
                .enumerate()
                .map(|(i, (id, label, selected, handler))| {
                    div()
                        .id(ElementId::Name(id))
                        .h(ui_rem(40.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .when(i + 1 < count, |el| {
                            el.border_b_1().border_color(theme.hairline())
                        })
                        .on_mouse_down(MouseButton::Left, handler)
                        .child(
                            div()
                                .text_size(ui_rem(tk::TEXT_LABEL))
                                .font_weight(if selected {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(theme.text_primary())
                                .child(label),
                        )
                        .when(selected, |el| {
                            el.child(svg_icon("icons/check.svg", 15.0, theme.accent()))
                        })
                }),
        )
}

/// Proportional multi-segment horizontal progress bar.
pub fn render_progress_bar(
    segments: &[(f32, Hsla)],
    height_px: f32,
    theme: &impl Theme,
) -> impl IntoElement {
    div()
        .w_full()
        .h(ui_rem(height_px))
        .rounded_full()
        .bg(theme.control_bg())
        .overflow_hidden()
        .flex()
        .children(
            segments
                .iter()
                .filter(|(r, _)| *r > 0.0)
                .map(|(ratio, color)| {
                    let clamped = ratio.clamp(0.0, 1.0);
                    div().h_full().w(relative(clamped)).bg(*color)
                }),
        )
}

/// Centered soft icon badge + muted label empty state.
pub fn render_empty_state(
    icon_path: &'static str,
    message: impl Into<SharedString>,
    theme: &impl Theme,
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
                .child(svg_icon(icon_path, 20.0, theme.text_muted())),
        )
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted())
                .child(message.into()),
        )
}

/// Renders a paper-elevated card container following `design-system.md`.
pub fn card(theme: &impl Theme) -> Div {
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

pub fn render_text_button<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    theme: &impl Theme,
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
        .text_color(theme.text_muted())
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover_bg()).text_color(theme.text_primary()))
        .active(|s| s.opacity(0.80))
        .on_mouse_down(MouseButton::Left, handler)
        .child(label.into())
}

/// Controlled checkbox. The host supplies the current state.
pub fn checkbox(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    theme: &impl Theme,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(ui_rem(tk::GAP_COMPACT))
        .min_h(ui_rem(tk::CONTROL_H))
        .text_size(ui_rem(tk::TEXT_LABEL))
        .text_color(theme.text_primary())
        .child(
            div()
                .size(ui_rem(tk::CHECK_SIZE))
                .rounded(ui_rem(tk::RADIUS_INNER))
                .border_1()
                .flex()
                .items_center()
                .justify_center()
                .border_color(if checked {
                    theme.accent()
                } else {
                    theme.text_muted()
                })
                .when(checked, |e| {
                    e.bg(theme.accent())
                        .text_color(theme.on_accent_text())
                        .child("✓")
                }),
        )
        .child(label.into())
        .when(disabled, |e| e.opacity(0.5))
        .when(!disabled, |e| {
            e.cursor_pointer()
                .on_click(move |_, w, cx| change(!checked, w, cx))
        })
}

pub fn shortcut(keys: impl Into<SharedString>, theme: &impl Theme) -> Div {
    pill(theme.control_bg(), theme.text_primary(), keys)
        .border_1()
        .border_color(theme.hairline())
}

/// Wrap a host-owned text input, preserving its focus, IME and editing state.
pub fn field(
    input: impl IntoElement,
    error: Option<SharedString>,
    focused: bool,
    theme: &impl Theme,
) -> Div {
    let border = if error.is_some() {
        theme.danger()
    } else if focused {
        theme.accent()
    } else {
        theme.card_border()
    };
    div()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::TITLE_GAP))
        .child(
            div()
                .min_h(ui_rem(tk::CONTROL_H))
                .flex()
                .items_center()
                .px(ui_rem(tk::CONTROL_PX))
                .bg(theme.card_bg())
                .border_1()
                .border_color(border)
                .rounded(ui_rem(tk::RADIUS))
                .child(input),
        )
        .when_some(error, |e, msg| {
            e.child(
                div()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.destructive_text())
                    .child(msg),
            )
        })
}
