//! Small, shared motion helpers ported from ZMark.

use std::time::{Duration, Instant};

use gpui::{
    div, ease_out_quint, linear, percentage, point, pulsating_between, px, relative, size, svg,
    Animation, AnimationExt, AnyElement, App, AvailableSpace, Bounds, ContentMask, Element,
    ElementId, GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, ParentElement,
    Pixels, Position, SharedString, SpringConfig, SpringState, Style, Styled, Transformation,
    Window,
};

use crate::{ui_px, ui_rem};

/// Advances the pulse generation only on a clean -> dirty transition.
pub fn advance_dirty_generation(was_dirty: bool, is_dirty: bool, generation: u64) -> (u64, bool) {
    let generation = if is_dirty && !was_dirty {
        generation.wrapping_add(1)
    } else {
        generation
    };
    (generation, is_dirty)
}

/// Applies a one-shot `ease_out_quint` animation, or returns the element as-is
/// when reduced motion is requested.
pub fn animated<E: IntoElement + 'static>(
    element: E,
    reduce_motion: bool,
    id: impl Into<SharedString>,
    duration_ms: u64,
    animator: impl Fn(E, f32) -> E + 'static,
) -> AnyElement {
    if reduce_motion {
        element.into_any_element()
    } else {
        element
            .with_animation(
                ElementId::Name(id.into()),
                Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_quint()),
                animator,
            )
            .into_any_element()
    }
}

/// Continuously rotating SVG icon while loading, or static when `reduce_motion` is true.
pub fn spinning_icon(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    size_px: f32,
    color: Hsla,
    reduce_motion: bool,
) -> AnyElement {
    let icon = svg()
        .path(icon_path)
        .size(ui_rem(size_px))
        .text_color(color)
        .flex_shrink_0();
    if reduce_motion {
        icon.into_any_element()
    } else {
        icon.with_animation(
            ElementId::Name(id.into()),
            Animation::new(Duration::from_millis(850))
                .repeat()
                .with_easing(linear),
            |el, delta| el.with_transformation(Transformation::rotate(percentage(delta))),
        )
        .into_any_element()
    }
}

/// Subtle breathing placeholder pill shown while a latency test or probe is in flight.
pub fn pulsing_bar(
    id: impl Into<SharedString>,
    width_px: f32,
    height_px: f32,
    color: Hsla,
    reduce_motion: bool,
) -> AnyElement {
    let bar = div()
        .w(ui_rem(width_px))
        .h(ui_rem(height_px))
        .rounded_full()
        .bg(color)
        .flex_shrink_0();
    if reduce_motion {
        bar.opacity(0.55).into_any_element()
    } else {
        bar.with_animation(
            ElementId::Name(id.into()),
            Animation::new(Duration::from_millis(1100))
                .repeat()
                .with_easing(pulsating_between(0.28, 0.78)),
            |el, delta| el.opacity(delta),
        )
        .into_any_element()
    }
}

/// Subtle dot that pulses gently when `pulsing` is true (respecting `reduce_motion`).
pub fn pulsing_dot(
    id: impl Into<SharedString>,
    size_px: f32,
    color: Hsla,
    pulsing: bool,
    reduce_motion: bool,
) -> AnyElement {
    let dot = div()
        .size(ui_rem(size_px))
        .rounded_full()
        .flex_shrink_0()
        .bg(color);
    if !pulsing || reduce_motion {
        dot.into_any_element()
    } else {
        dot.with_animation(
            ElementId::Name(id.into()),
            Animation::new(Duration::from_millis(1100))
                .repeat()
                .with_easing(pulsating_between(0.38, 1.0)),
            |el, delta| el.opacity(delta),
        )
        .into_any_element()
    }
}

/// Gentle fade-in when a new latency reading lands.
pub fn fade_in_value<E: Styled + IntoElement + 'static>(
    element: E,
    id: impl Into<SharedString>,
    reduce_motion: bool,
) -> AnyElement {
    animated(element, reduce_motion, id, 220, |el, delta| {
        el.opacity(0.32 + 0.68 * delta)
    })
}

const FOLDER_EASING: gpui_base::motion::Easing = gpui_base::motion::Easing::CubicBezier {
    x1: 0.32,
    y1: 0.72,
    x2: 0.0,
    y2: 1.0,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpringSample {
    pub value: f32,
    pub velocity: f32,
    pub running: bool,
}

#[derive(Clone, Copy, Debug)]
struct FolderSpringInner {
    from: f32,
    target: f32,
    started_at: Instant,
    duration: Duration,
    last_value: f32,
    running: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FolderSpring {
    inner: Option<FolderSpringInner>,
}

fn folder_transition_duration(target: f32, rows: usize) -> Duration {
    let ms = if target >= 0.5 {
        (175 + rows as u64 * 4).clamp(190, 260)
    } else {
        (145 + rows as u64 * 3).clamp(155, 220)
    };
    Duration::from_millis(ms)
}

impl FolderSpring {
    pub fn is_running(&self) -> bool {
        self.inner.is_some_and(|inner| inner.running)
    }

    pub fn seed_position(&mut self, position: f32, now: Instant) {
        let clamped = position.clamp(0.0, 1.0);
        self.inner = Some(FolderSpringInner {
            from: clamped,
            target: clamped,
            started_at: now,
            duration: Duration::ZERO,
            last_value: clamped,
            running: false,
        });
    }

    pub fn sample(
        &mut self,
        target: f32,
        rows: usize,
        reduce_motion: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> SpringSample {
        let now = cx.background_executor().now();
        let target = target.clamp(0.0, 1.0);
        let Some(inner) = &mut self.inner else {
            self.inner = Some(FolderSpringInner {
                from: target,
                target,
                started_at: now,
                duration: Duration::ZERO,
                last_value: target,
                running: false,
            });
            return SpringSample {
                value: target,
                velocity: 0.0,
                running: false,
            };
        };

        if reduce_motion || cx.reduce_motion() {
            inner.from = target;
            inner.target = target;
            inner.started_at = now;
            inner.duration = Duration::ZERO;
            inner.last_value = target;
            inner.running = false;
            return SpringSample {
                value: target,
                velocity: 0.0,
                running: false,
            };
        }

        let eval = |state: &FolderSpringInner| -> (f32, bool) {
            if !state.running || state.duration.is_zero() {
                return (state.target, false);
            }
            let elapsed = now.saturating_duration_since(state.started_at);
            if elapsed >= state.duration {
                return (state.target, false);
            }
            let t = (elapsed.as_secs_f32() / state.duration.as_secs_f32()).clamp(0.0, 1.0);
            let k = FOLDER_EASING.sample(t).clamp(0.0, 1.0);
            (state.from + (state.target - state.from) * k, true)
        };

        let (current, still_running) = eval(inner);
        if (inner.target - target).abs() > 1e-4 {
            let distance = (target - current).abs().clamp(0.25, 1.0);
            let base = folder_transition_duration(target, rows);
            inner.from = current;
            inner.target = target;
            inner.started_at = now;
            inner.duration = base.mul_f32(distance);
            inner.last_value = current;
            inner.running = (target - current).abs() > 1e-4;
            if inner.running {
                window.request_animation_frame();
            }
            return SpringSample {
                value: current,
                velocity: 0.0,
                running: inner.running,
            };
        }

        inner.last_value = current;
        inner.running = still_running;
        if still_running {
            window.request_animation_frame();
        } else {
            inner.from = target;
            inner.duration = Duration::ZERO;
        }
        SpringSample {
            value: current,
            velocity: 0.0,
            running: still_running,
        }
    }
}

const MORPH_SPRING: SpringConfig = SpringConfig::new(144., 24., 1.);

/// Critically damped morph spring that preserves velocity across reversals.
#[derive(Default)]
pub struct Morph {
    last: Option<Instant>,
    state: SpringState,
    target: f32,
}

impl Morph {
    fn advance(&mut self, active: bool, snap: bool, now: Instant) -> f32 {
        let target = f32::from(active);
        let resting = SpringState {
            position: target,
            velocity: 0.,
        };
        self.state = match self.last.replace(now) {
            Some(last) if !snap => {
                // Limit a single visible step after a late frame. A long pause
                // (e.g. an occluded window) should finish the previous motion.
                let elapsed = now.duration_since(last).as_secs_f32();
                let dt = if elapsed < 0.75 {
                    elapsed.min(1. / 30.)
                } else {
                    elapsed
                };
                MORPH_SPRING.step(self.state, self.target, dt)
            }
            _ => resting,
        };
        self.target = target;
        if MORPH_SPRING.is_settled(self.state, target, 0.002) {
            self.state = resting;
        }
        self.state.position.clamp(0., 1.)
    }

    pub fn sample(&mut self, active: bool, reduce: bool, now: Instant, window: &mut Window) -> f32 {
        let value = self.advance(active, reduce || !window.is_visible(), now);
        if self.state.position != self.target || self.state.velocity != 0. {
            window.request_animation_frame();
        }
        value
    }
}

pub(crate) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn folder_content_opacity(value: f32, expanded: bool) -> f32 {
    if expanded {
        smoothstep(0.0, 0.55, value)
    } else {
        smoothstep(0.05, 0.72, value)
    }
}

pub fn lerp_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    Hsla {
        h: a.h + (b.h - a.h) * t,
        s: a.s + (b.s - a.s) * t,
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Measured vertical reveal that computes child height in `request_layout` so
/// frame 0 never collapses to 0px, with a subtle vertical slide offset.
pub struct FolderReveal {
    id: ElementId,
    progress: f32,
    width_hint: f32,
    max_animated_height: Option<f32>,
    child: AnyElement,
}

impl FolderReveal {
    pub fn new(
        id: impl Into<ElementId>,
        progress: f32,
        width_hint: f32,
        max_animated_height: Option<f32>,
        child: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            progress,
            width_hint,
            max_animated_height,
            child: div()
                .w_full()
                .flex()
                .flex_col()
                .child(child)
                .into_any_element(),
        }
    }
}

impl Element for FolderReveal {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let width = self.width_hint.max(120.0);
        let measured = self.child.layout_as_root(
            size(
                AvailableSpace::Definite(px(width)),
                AvailableSpace::MaxContent,
            ),
            window,
            cx,
        );
        let natural_h = f32::from(measured.height);
        let effective_h = self
            .max_animated_height
            .map_or(natural_h, |cap| natural_h.min(cap));
        let progress = self.progress.clamp(0.0, 1.0);
        let displayed_h = (effective_h * progress).max(0.0);
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = px(displayed_h).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.child.layout_as_root(
            size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::MaxContent,
            ),
            window,
            cx,
        );
        let progress = self.progress.clamp(0.0, 1.0);
        let y_offset = px(-6.0 * (1.0 - progress));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.child.prepaint_at(
                point(bounds.origin.x, bounds.origin.y + y_offset),
                window,
                cx,
            );
        });
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.child.paint(window, cx);
        });
    }
}

#[derive(Clone, Copy, Debug)]
struct SmoothHeightState {
    from_h: f32,
    target_h: f32,
    started_at: Instant,
    duration: Duration,
    initialized: bool,
}

impl Default for SmoothHeightState {
    fn default() -> Self {
        Self {
            from_h: 0.0,
            target_h: 0.0,
            started_at: Instant::now(),
            duration: Duration::ZERO,
            initialized: false,
        }
    }
}

impl SmoothHeightState {
    fn sample(&self, now: Instant) -> (f32, bool) {
        if !self.initialized || self.duration.is_zero() {
            return (self.target_h, false);
        }
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed >= self.duration {
            return (self.target_h, false);
        }
        let t = (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0);
        let k = FOLDER_EASING.sample(t).clamp(0.0, 1.0);
        (self.from_h + (self.target_h - self.from_h) * k, true)
    }
}

#[derive(Clone, Copy)]
pub struct SmoothHeightLayoutState {
    measure_w: f32,
    running: bool,
}

/// Smoothly animates container height whenever its child's natural height changes
/// (e.g. responsive grid column changes, switching strategy groups, or status changes).
pub struct SmoothHeight {
    id: ElementId,
    container_w: f32,
    inset_1x: f32,
    reduce_motion: bool,
    child: AnyElement,
}

pub fn smooth_height(
    id: impl Into<SharedString>,
    container_w: f32,
    inset_1x: f32,
    reduce_motion: bool,
    child: impl IntoElement,
) -> SmoothHeight {
    SmoothHeight {
        id: ElementId::Name(id.into()),
        container_w,
        inset_1x,
        reduce_motion,
        child: div()
            .w_full()
            .flex()
            .flex_col()
            .child(child)
            .into_any_element(),
    }
}

impl Element for SmoothHeight {
    type RequestLayoutState = SmoothHeightLayoutState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let scale = f32::from(ui_px(1.0, window));
        let measure_w = (self.container_w - self.inset_1x * scale).max(80.0);
        let measured = self.child.layout_as_root(
            size(
                AvailableSpace::Definite(px(measure_w)),
                AvailableSpace::MaxContent,
            ),
            window,
            cx,
        );
        let natural_h = f32::from(measured.height);
        let now = cx.background_executor().now();
        let reduce = self.reduce_motion || cx.reduce_motion();

        let (displayed_h, running) = window.with_element_state(
            global_id.expect("SmoothHeight has an id"),
            |state: Option<SmoothHeightState>, _| {
                let mut st = state.unwrap_or_default();
                if !st.initialized || reduce {
                    st = SmoothHeightState {
                        from_h: natural_h,
                        target_h: natural_h,
                        started_at: now,
                        duration: Duration::ZERO,
                        initialized: true,
                    };
                    return ((natural_h, false), st);
                }
                if (st.target_h - natural_h).abs() > 1.5 {
                    let (cur_h, _) = st.sample(now);
                    st.from_h = cur_h;
                    st.target_h = natural_h;
                    st.started_at = now;
                    st.duration = Duration::from_millis(210);
                } else if !st.sample(now).1 {
                    st.target_h = natural_h;
                }
                (st.sample(now), st)
            },
        );

        if running {
            window.request_animation_frame();
        }

        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = px(displayed_h.max(0.0)).into();
        (
            window.request_layout(style, None, cx),
            SmoothHeightLayoutState { measure_w, running },
        )
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        req: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if (f32::from(bounds.size.width) - req.measure_w).abs() > 0.5 {
            self.child.layout_as_root(
                size(
                    AvailableSpace::Definite(bounds.size.width),
                    AvailableSpace::MaxContent,
                ),
                window,
                cx,
            );
        }
        if req.running {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                self.child.prepaint_at(bounds.origin, window, cx);
            });
        } else {
            self.child.prepaint_at(bounds.origin, window, cx);
        }
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        req: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if req.running {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                self.child.paint(window, cx);
            });
        } else {
            self.child.paint(window, cx);
        }
    }
}

#[derive(Clone, Debug, Default)]
struct CollapsibleState {
    spring: FolderSpring,
    last_natural_h: f32,
    initialized: bool,
}

#[derive(Clone, Copy)]
pub struct CollapsibleLayoutState {
    render_child: bool,
    clip: bool,
    progress: f32,
    measure_w: f32,
}

/// Smoothly expands/collapses an optional section (including its top/bottom spacing)
/// without leaving phantom gaps when collapsed or clipping card shadows once settled.
pub struct CollapsibleSection {
    id: ElementId,
    expanded: bool,
    container_w: f32,
    inset_1x: f32,
    gap_top_1x: f32,
    gap_bottom_1x: f32,
    reduce_motion: bool,
    child: Option<AnyElement>,
}

pub fn collapsible(
    id: impl Into<SharedString>,
    expanded: bool,
    container_w: f32,
    inset_1x: f32,
    reduce_motion: bool,
    child: Option<AnyElement>,
) -> CollapsibleSection {
    CollapsibleSection {
        id: ElementId::Name(id.into()),
        expanded,
        container_w,
        inset_1x,
        gap_top_1x: 0.0,
        gap_bottom_1x: 0.0,
        reduce_motion,
        child: child.map(|el| {
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(el)
                .into_any_element()
        }),
    }
}

impl CollapsibleSection {
    pub fn gap_top(mut self, px_1x: f32) -> Self {
        self.gap_top_1x = px_1x;
        self
    }

    pub fn gap_bottom(mut self, px_1x: f32) -> Self {
        self.gap_bottom_1x = px_1x;
        self
    }
}

impl Element for CollapsibleSection {
    type RequestLayoutState = CollapsibleLayoutState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let scale = f32::from(ui_px(1.0, window));
        let measure_w = (self.container_w - self.inset_1x * scale).max(80.0);
        let now = cx.background_executor().now();
        let target = if self.expanded && self.child.is_some() {
            1.0
        } else {
            0.0
        };
        let reduce = self.reduce_motion;
        let expanded = self.expanded;

        let (progress, running, prev_h) = window.with_element_state(
            global_id.expect("CollapsibleSection has an id"),
            |state: Option<CollapsibleState>, window| {
                let mut st = state.unwrap_or_default();
                if !st.initialized {
                    st.spring.seed_position(target, now);
                    st.initialized = true;
                }
                let sample = st.spring.sample(target, 4, reduce, window, cx);
                ((sample.value, sample.running, st.last_natural_h), st)
            },
        );

        let animating = progress > 0.005 && progress < 0.999;
        if animating {
            if let Some(child) = self.child.take() {
                let alpha = folder_content_opacity(progress, expanded);
                self.child = Some(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .opacity(alpha)
                        .child(child)
                        .into_any_element(),
                );
            }
        }

        let natural_h = if let Some(child) = self.child.as_mut() {
            if expanded || progress > 0.005 {
                let measured = child.layout_as_root(
                    size(
                        AvailableSpace::Definite(px(measure_w)),
                        AvailableSpace::MaxContent,
                    ),
                    window,
                    cx,
                );
                let h = f32::from(measured.height);
                window.with_element_state(
                    global_id.expect("CollapsibleSection has an id"),
                    |state: Option<CollapsibleState>, _| {
                        let mut st = state.unwrap_or_default();
                        st.last_natural_h = h;
                        ((), st)
                    },
                );
                h
            } else {
                prev_h
            }
        } else {
            prev_h
        };

        let mut style = Style::default();
        style.size.width = relative(1.0).into();

        if progress <= 0.005 || (self.child.is_none() && prev_h <= 0.5) {
            style.size.height = px(0.0).into();
            return (
                window.request_layout(style, None, cx),
                CollapsibleLayoutState {
                    render_child: false,
                    clip: false,
                    progress: 0.0,
                    measure_w,
                },
            );
        }

        let top_margin = self.gap_top_1x * scale * progress;
        let bottom_margin = self.gap_bottom_1x * scale * progress;
        if top_margin > 0.01 {
            style.margin.top = px(top_margin).into();
        }
        if bottom_margin > 0.01 {
            style.margin.bottom = px(bottom_margin).into();
        }

        let settled_open = progress >= 0.999 && !running;
        let displayed_h = if settled_open {
            natural_h
        } else {
            (natural_h * progress).max(0.0)
        };
        style.size.height = px(displayed_h).into();

        (
            window.request_layout(style, None, cx),
            CollapsibleLayoutState {
                render_child: self.child.is_some(),
                clip: !settled_open,
                progress,
                measure_w,
            },
        )
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        req: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if !req.render_child {
            return;
        }
        let Some(child) = self.child.as_mut() else {
            return;
        };
        if (f32::from(bounds.size.width) - req.measure_w).abs() > 0.5 {
            child.layout_as_root(
                size(
                    AvailableSpace::Definite(bounds.size.width),
                    AvailableSpace::MaxContent,
                ),
                window,
                cx,
            );
        }
        if req.clip {
            let y_offset = px(-6.0 * (1.0 - req.progress.clamp(0.0, 1.0)));
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                child.prepaint_at(
                    point(bounds.origin.x, bounds.origin.y + y_offset),
                    window,
                    cx,
                );
            });
        } else {
            child.prepaint_at(bounds.origin, window, cx);
        }
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        req: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !req.render_child {
            return;
        }
        let Some(child) = self.child.as_mut() else {
            return;
        };
        if req.clip {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                child.paint(window, cx);
            });
        } else {
            child.paint(window, cx);
        }
    }
}

#[derive(Clone, Debug, Default)]
struct SmoothWidthState {
    spring: FolderSpring,
    initialized: bool,
}

#[derive(Clone, Copy)]
pub struct SmoothWidthLayoutState {
    render_child: bool,
    clip: bool,
    progress: f32,
    target_w_px: f32,
}

/// Smoothly slides a fixed-width horizontal drawer in/out (e.g. Connection Details drawer).
pub struct SmoothWidth {
    id: ElementId,
    open: bool,
    target_w_1x: f32,
    gap_left_1x: f32,
    reduce_motion: bool,
    child: Option<AnyElement>,
}

pub fn smooth_width(
    id: impl Into<SharedString>,
    open: bool,
    target_w_1x: f32,
    gap_left_1x: f32,
    reduce_motion: bool,
    child: Option<AnyElement>,
) -> SmoothWidth {
    SmoothWidth {
        id: ElementId::Name(id.into()),
        open,
        target_w_1x,
        gap_left_1x,
        reduce_motion,
        child,
    }
}

impl Element for SmoothWidth {
    type RequestLayoutState = SmoothWidthLayoutState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let scale = f32::from(ui_px(1.0, window));
        let target_w_px = self.target_w_1x * scale;
        let now = cx.background_executor().now();
        let target = if self.open && self.child.is_some() {
            1.0
        } else {
            0.0
        };
        let reduce = self.reduce_motion;
        let open = self.open;

        let (progress, running) = window.with_element_state(
            global_id.expect("SmoothWidth has an id"),
            |state: Option<SmoothWidthState>, window| {
                let mut st = state.unwrap_or_default();
                if !st.initialized {
                    st.spring.seed_position(target, now);
                    st.initialized = true;
                }
                let sample = st.spring.sample(target, 4, reduce, window, cx);
                ((sample.value, sample.running), st)
            },
        );

        let mut style = Style::default();
        style.size.height = relative(1.0).into();
        style.flex_shrink = 0.0;

        if progress <= 0.005 || self.child.is_none() {
            style.size.width = px(0.0).into();
            return (
                window.request_layout(style, None, cx),
                SmoothWidthLayoutState {
                    render_child: false,
                    clip: false,
                    progress: 0.0,
                    target_w_px,
                },
            );
        }

        let left_margin = self.gap_left_1x * scale * progress;
        if left_margin > 0.01 {
            style.margin.left = px(left_margin).into();
        }
        let settled_open = progress >= 0.999 && !running;
        style.size.width = px(if settled_open {
            target_w_px
        } else {
            (target_w_px * progress).max(0.0)
        })
        .into();

        if !settled_open {
            if let Some(child) = self.child.take() {
                let alpha = folder_content_opacity(progress, open);
                self.child = Some(
                    div()
                        .size_full()
                        .opacity(alpha)
                        .child(child)
                        .into_any_element(),
                );
            }
        }

        (
            window.request_layout(style, None, cx),
            SmoothWidthLayoutState {
                render_child: true,
                clip: !settled_open,
                progress,
                target_w_px,
            },
        )
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        req: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        if !req.render_child {
            return;
        }
        let Some(child) = self.child.as_mut() else {
            return;
        };
        child.layout_as_root(
            size(
                AvailableSpace::Definite(px(req.target_w_px)),
                AvailableSpace::Definite(bounds.size.height),
            ),
            window,
            cx,
        );
        if req.clip {
            let x_offset = px(10.0 * (1.0 - req.progress.clamp(0.0, 1.0)));
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                child.prepaint_at(
                    point(bounds.origin.x + x_offset, bounds.origin.y),
                    window,
                    cx,
                );
            });
        } else {
            child.prepaint_at(bounds.origin, window, cx);
        }
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        req: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !req.render_child {
            return;
        }
        let Some(child) = self.child.as_mut() else {
            return;
        };
        if req.clip {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                child.paint(window, cx);
            });
        } else {
            child.paint(window, cx);
        }
    }
}

#[derive(Clone, Copy)]
struct AnimatedBgState {
    from_bg: Hsla,
    target_bg: Hsla,
    from_border: Option<Hsla>,
    target_border: Option<Hsla>,
    started_at: Instant,
}

impl AnimatedBgState {
    fn sample(&self, now: Instant) -> (Hsla, Option<Hsla>, bool) {
        let dur = Duration::from_millis(200);
        let elapsed = now.saturating_duration_since(self.started_at);
        if elapsed >= dur {
            return (self.target_bg, self.target_border, false);
        }
        let t = (elapsed.as_secs_f32() / dur.as_secs_f32()).clamp(0.0, 1.0);
        let k = ease_out_quint()(t);
        let bg = lerp_hsla(self.from_bg, self.target_bg, k);
        let border = match (self.from_border, self.target_border) {
            (Some(a), Some(b)) => Some(lerp_hsla(a, b, k)),
            (_, b) => b,
        };
        (bg, border, true)
    }
}

/// Absolute full-size background layer that smoothly interpolates color & optional border.
pub struct AnimatedBg {
    id: ElementId,
    bg: Hsla,
    border: Option<Hsla>,
    radius_1x: f32,
    reduce_motion: bool,
}

pub fn animated_bg(
    id: impl Into<SharedString>,
    bg: Hsla,
    border: Option<Hsla>,
    radius_1x: f32,
    reduce_motion: bool,
) -> AnimatedBg {
    AnimatedBg {
        id: ElementId::Name(id.into()),
        bg,
        border,
        radius_1x,
        reduce_motion,
    }
}

impl Element for AnimatedBg {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.position = Position::Absolute;
        style.inset.top = px(0.0).into();
        style.inset.left = px(0.0).into();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let now = cx.background_executor().now();
        let reduce = self.reduce_motion || cx.reduce_motion();
        let target_bg = self.bg;
        let target_border = self.border;

        let (cur_bg, cur_border, running) = window.with_element_state(
            global_id.expect("AnimatedBg has an id"),
            |state: Option<AnimatedBgState>, _| {
                let settled = AnimatedBgState {
                    from_bg: target_bg,
                    target_bg,
                    from_border: target_border,
                    target_border,
                    started_at: now - Duration::from_millis(200),
                };
                let mut st = state.unwrap_or(settled);
                if reduce {
                    st = settled;
                } else if st.target_bg != target_bg || st.target_border != target_border {
                    let (prev_bg, prev_border, _) = st.sample(now);
                    st = AnimatedBgState {
                        from_bg: prev_bg,
                        target_bg,
                        from_border: prev_border,
                        target_border,
                        started_at: now,
                    };
                }
                (st.sample(now), st)
            },
        );

        if running {
            window.request_animation_frame();
        }

        let mut layer = div().size_full().bg(cur_bg);
        if self.radius_1x >= 900.0 {
            layer = layer.rounded_full();
        } else {
            layer = layer.rounded(ui_rem(self.radius_1x));
        }
        if let Some(b) = cur_border {
            layer = layer.border_1().border_color(b);
        }
        let mut el = layer.into_any_element();
        el.layout_as_root(
            size(
                AvailableSpace::Definite(bounds.size.width),
                AvailableSpace::Definite(bounds.size.height),
            ),
            window,
            cx,
        );
        el.prepaint_at(bounds.origin, window, cx);
        Some(el)
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        el: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(el) = el {
            el.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_pulse_only_advances_on_clean_to_dirty() {
        assert_eq!(advance_dirty_generation(false, true, 4), (5, true));
        assert_eq!(advance_dirty_generation(true, true, 5), (5, true));
        assert_eq!(advance_dirty_generation(true, false, 5), (5, false));
        assert_eq!(advance_dirty_generation(false, true, 5), (6, true));
    }

    #[test]
    fn lerp_hsla_clamps_endpoints() {
        let a = Hsla {
            h: 0.0,
            s: 0.2,
            l: 0.4,
            a: 0.5,
        };
        let b = Hsla {
            h: 0.6,
            s: 0.8,
            l: 0.9,
            a: 1.0,
        };
        assert_eq!(lerp_hsla(a, b, -0.5), a);
        assert_eq!(lerp_hsla(a, b, 1.5), b);
        let mid = lerp_hsla(a, b, 0.5);
        assert!((mid.h - 0.3).abs() < 1e-5);
        assert!((mid.s - 0.5).abs() < 1e-5);
        assert!((mid.l - 0.65).abs() < 1e-5);
        assert!((mid.a - 0.75).abs() < 1e-5);
    }

    #[test]
    fn folder_content_opacity_is_monotonic() {
        for expanded in [true, false] {
            let mut prev = 0.0;
            for step in 0..=10 {
                let v = step as f32 / 10.0;
                let op = folder_content_opacity(v, expanded);
                assert!(op >= prev - 1e-6);
                assert!((0.0..=1.0).contains(&op));
                prev = op;
            }
            assert_eq!(folder_content_opacity(1.0, expanded), 1.0);
        }
    }

    #[test]
    fn morph_eases_in_and_out_and_preserves_velocity_on_reversal() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut m = Morph::default();
        assert_eq!(m.advance(false, false, start), 0.);
        assert_eq!(m.advance(true, false, at(5000)), 0.);
        let frames: Vec<_> = (1..=40)
            .map(|frame| m.advance(true, false, at(5000 + frame * 20)))
            .collect();
        let peak_step = frames[4] - frames[3];
        let tail_step = frames[20] - frames[19];
        assert!(0. < tail_step && tail_step < frames[0] && frames[0] < peak_step);
        assert_eq!(frames[39], 1.);
        m.advance(false, false, at(5900));
        // A 100 ms stall must not skip the entire leading edge of the turn.
        let position = m.advance(false, false, at(6000));
        assert!(position > 0.9 && position < 1.);
        let velocity = m.state.velocity;
        assert!(velocity < 0.);
        assert_eq!(m.advance(true, false, at(6000)), position);
        assert_eq!(m.state.velocity, velocity);
        assert!(m.advance(true, false, at(6010)) < position);
        assert_eq!(m.advance(true, true, at(6020)), 1.);
        assert_eq!(m.state.velocity, 0.);
    }
}
