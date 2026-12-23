use std::f32::consts::TAU;
use std::time::Instant;

use gpui::{
    div, radians, size, svg, Animation, AnimationExt, App, Div, Hsla, IntoElement, ParentElement,
    Styled, TimedTransformation, Transformation, Window,
};

use crate::{tokens as tk, views::ui_rem};

const PETALS: &[u8] = include_bytes!("../../../../assets/brand/home-petals.svg");
pub(super) use rclash_state::connection_orbit::Phase;
use rclash_state::connection_orbit::{ConnectionOrbit as Orbit, RUN_PERIOD};

pub(super) struct ConnectionOrbit(Orbit);

impl ConnectionOrbit {
    pub(super) fn new(now: Instant) -> Self {
        Self(Orbit::new(now))
    }

    pub(super) fn start(&mut self, now: Instant) {
        self.0.start(now);
    }

    pub(super) fn render(
        &mut self,
        phase: Phase,
        accent: Hsla,
        reduce_motion: bool,
        window: &mut Window,
        cx: &App,
    ) -> Div {
        let now = cx.background_executor().now();
        let (pose, changing) = self
            .0
            .advance(phase, now, reduce_motion || cx.reduce_motion());
        let image = svg()
            .data(PETALS)
            .size(ui_rem(tk::HOME_ORBIT_SIZE))
            .flex_shrink_0()
            .text_color(accent.opacity(pose.alpha));
        let transform = Transformation::rotate(radians(TAU * pose.turns))
            .with_scaling(size(pose.scale, pose.scale));
        let image = if window.is_visible() && !changing && self.0.phase() == Phase::Running {
            // Only resample the subtle breathing here. GPUI rotates the cached sprite
            // between samples, with its shared clock offset to preserve our angle.
            image
                .with_animation(
                    "home-orbit-breath",
                    Animation::new(RUN_PERIOD)
                        .repeat_synced()
                        .with_max_fps(12.0),
                    move |image, clock| {
                        let base = transform.with_rotation(radians(TAU * (pose.turns - clock)));
                        image.with_timed_transformation(
                            TimedTransformation::rotation(RUN_PERIOD, base).with_max_fps(30.0),
                        )
                    },
                )
                .into_any_element()
        } else {
            if window.is_visible() && (changing || self.0.phase() == Phase::Starting) {
                window.request_animation_frame();
            }
            image.with_transformation(transform).into_any_element()
        };

        div()
            .absolute()
            .top(ui_rem(-tk::HOME_ORBIT_OFFSET_Y))
            .bottom(ui_rem(tk::HOME_ORBIT_OFFSET_Y))
            .right(ui_rem(
                (tk::HERO_ACTION_SIZE - tk::HOME_ORBIT_SIZE) / 2.0 + tk::HOME_ACTION_INSET
                    - tk::HOME_ORBIT_OFFSET_X,
            ))
            .w(ui_rem(tk::HOME_ORBIT_SIZE))
            .flex()
            .items_center()
            .child(image)
    }
}
