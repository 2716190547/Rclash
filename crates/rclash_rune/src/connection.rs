//! Rune rendering for the shared dashboard artwork.
use crate::Client;
use crate::{
    shell::tk,
    ui::{self, motion, Palette},
};
use rclash_core::models::EndpointHealth;
use rclash_state::{
    connection_mark::{lettering, outline, Segment},
    connection_orbit::{RUN_PERIOD, START_PERIOD},
};
use rune::{el, icon, El, Icon, LoopSpec, OwnedIcon, Path};
use std::f32::consts::TAU;

static PETALS: Icon = Icon::svg(
    "home-petals",
    include_str!("../../../assets/brand/home-petals.svg"),
);

pub(super) fn orbit(s: &Client, p: Palette) -> El {
    let size = tk::HOME_ORBIT_SIZE;
    let offset = (tk::HERO_ACTION_SIZE - size) / 2.;
    let connected = matches!(s.session.health, EndpointHealth::Connected);
    let starting = s.power_starting() && !connected;
    let stopping = s.power_stopping();
    let (alpha, period) = if starting {
        (tk::HOME_ORBIT_START_ALPHA, Some(START_PERIOD.as_secs_f64()))
    } else if connected && !stopping {
        (tk::HOME_ORBIT_RUNNING_ALPHA, Some(RUN_PERIOD.as_secs_f64()))
    } else {
        (tk::HOME_ORBIT_IDLE_ALPHA, None)
    };
    let mut petals = icon(&PETALS, size)
        .key("home-petals")
        .transition(rune::Transition::none())
        .color(ui::alpha(p.accent, alpha))
        .motion(motion::SETTLE)
        .inert();
    // Keep the parent orbit layer unscaled so home-petals stays on Rune's
    // zero-cost GPU RotationSlot fast path without full-tree frame rebuilds.
    let layer = el()
        .key("home-orbit")
        .absolute(
            offset + tk::HOME_ORBIT_OFFSET_X,
            offset - tk::HOME_ORBIT_OFFSET_Y,
        )
        .size(size, size)
        .center()
        .inert()
        .transition(rune::Transition::none());
    if let Some(period) = period.filter(|_| s.visible && !s.reduce_motion()) {
        // Drive at native display refresh rate so ProMotion panels stay smooth.
        petals = petals.looping(LoopSpec::rotation(period));
    }
    layer.child(petals)
}

pub(super) fn mark(s: &Client, width: f32, p: Palette) -> El {
    let connected = matches!(s.session.health, EndpointHealth::Connected);
    let region = s
        .exit_ip
        .as_ref()
        .filter(|_| connected)
        .map(|info| info.country_code.as_str());
    let code = rclash_state::connection_mark::region_code(region);
    let unit = width / tk::HOME_MARK_W;
    let height = tk::HOME_HERO_H * unit;
    let goal = if code.is_some() { 1.0_f32 } else { 0.0 };
    rune::memo(
        "home-mark",
        (
            code,
            width.to_bits(),
            p.accent.to_hex_u32(),
            p.surface.to_hex_u32(),
        ),
        || {
            let mut mark = el()
                .key("home-mark-shape")
                .transition(rune::Transition::none())
                .size(width, height)
                .shape_between_morph(
                    [],
                    goal,
                    motion::SETTLE,
                    ui::mix_progress,
                    move |_, pose, shape| {
                        let t = pose.copied().unwrap_or(goal);
                        let point = |[x, y]: [f32; 2]| [x * unit, y * unit];
                        let mark = outline(t);
                        let tips = ui::color(p.accent.over(p.surface, tk::HOME_MARK_TIPS_ALPHA));
                        let body = ui::color(p.accent.over(p.surface, tk::HOME_MARK_BODY_ALPHA));
                        let mut shape = shape;
                        for (segments, ink) in [(&mark.shard[..], tips), (&mark.bridge[..], body)] {
                            let mut path = Path::new();
                            for segment in segments {
                                path = match *segment {
                                    Segment::Move(end) => path.move_to(point(end)),
                                    Segment::Line(end) => path.line_to(point(end)),
                                    Segment::Quad(a, end) => path.quad_to(point(a), point(end)),
                                    Segment::Cubic(a, b, end) => {
                                        path.cubic_to(point(a), point(b), point(end))
                                    }
                                };
                            }
                            shape = shape.fill_path(&path.close(), ink);
                        }
                        shape.fill_path(
                            &Path::arc(point(mark.center), unit * mark.radius, 0., TAU).close(),
                            tips,
                        )
                    },
                );
            if let Some(cc) = code {
                let key = format!("region-{}{}", cc[0] as char, cc[1] as char);
                let letters = OwnedIcon::svg(key.clone(), lettering(cc));
                mark = mark.child(ui::fade_value(
                    icon(letters, 40. * unit)
                        .absolute(26.5 * unit, 19. * unit)
                        .color(ui::color(p.accent)),
                    key,
                    4.,
                ));
            }
            mark.clip_soft(0.).transition(rune::Transition::none())
        },
    )
}
