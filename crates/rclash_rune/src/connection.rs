//! Rune rendering for the shared dashboard artwork.
use crate::Client;
use crate::{
    shell::tk,
    ui::{self, motion, Palette},
};
use rclash_core::models::EndpointHealth;
use rclash_state::{
    connection_mark::{lettering, outline, Segment},
    connection_orbit::{BREATH_PERIOD, RUN_PERIOD, START_PERIOD},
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
    let (alpha, period, breath) = if s.power_stopping() {
        (0.085, Some(16.0), Some((2.4, 0.978, 1.008)))
    } else if s.power_active() {
        (
            tk::HOME_ORBIT_RUNNING_ALPHA,
            Some(RUN_PERIOD.as_secs_f64()),
            Some((BREATH_PERIOD.as_secs_f64(), 0.984, 1.016)),
        )
    } else if s.power_starting() {
        (
            tk::HOME_ORBIT_START_ALPHA,
            Some(START_PERIOD.as_secs_f64()),
            Some((2.1, 0.982, 1.028)),
        )
    } else {
        (tk::HOME_ORBIT_IDLE_ALPHA, None, None)
    };
    let mut petals = icon(&PETALS, size)
        .key("home-petals")
        .transition(rune::Transition::none())
        .color(ui::alpha(p.accent, alpha))
        .motion(motion::SETTLE);
    // Anchor directly inside the fixed-size power button slot so status/layout
    // updates never shift or stall the petal ring.
    let mut layer = el()
        .key("home-orbit")
        .absolute(
            offset + tk::HOME_ORBIT_OFFSET_X,
            offset - tk::HOME_ORBIT_OFFSET_Y,
        )
        .size(size, size)
        .center()
        .inert()
        .transition(rune::Transition::none());
    let animate = s.visible && !s.reduce_motion();
    if animate {
        if let Some(period) = period {
            // Drive at native display refresh rate so ProMotion panels stay smooth.
            petals = petals.looping(LoopSpec::rotation(period));
        }
        if let Some((b_period, low, high)) = breath {
            layer = layer.looping(LoopSpec::scale(b_period, 0., low, high));
        }
    }
    layer.child(petals)
}

pub(super) fn mark(s: &Client, width: f32, p: Palette) -> El {
    let connected = matches!(s.session.health, EndpointHealth::Connected);
    let starting = s.power_starting();
    let stopping = s.power_stopping();
    let region = s
        .exit_ip
        .as_ref()
        .filter(|_| connected)
        .map(|info| info.country_code.as_str());
    let code = rclash_state::connection_mark::region_code(region);
    let unit = width / tk::HOME_MARK_W;
    let height = tk::HOME_HERO_H * unit;
    let goal = if code.is_some() { 1.0_f32 } else { 0.0 };
    let artwork = rune::memo(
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
    );
    // Distinct breathing signatures per state layered outside the cached mark
    // so vector morphing stays cheap while GPU transform/opacity runs smoothly.
    let (scale_spec, opacity_spec, rest_opacity) = if stopping {
        (
            LoopSpec::scale(1.6, 0., 0.945, 0.995),
            LoopSpec::opacity(1.6, 0., 0.56, 0.88),
            0.80,
        )
    } else if starting {
        (
            LoopSpec::scale(1.25, 0., 0.955, 1.045),
            LoopSpec::opacity(1.25, 0., 0.68, 1.0),
            0.90,
        )
    } else if connected {
        (
            LoopSpec::scale(4.2, 0., 0.986, 1.022),
            LoopSpec::opacity(4.2, 0., 0.90, 1.0),
            1.0,
        )
    } else {
        (
            LoopSpec::scale(6.0, 0., 0.988, 1.006),
            LoopSpec::opacity(6.0, 0., 0.58, 0.78),
            0.68,
        )
    };
    let mut breath = el()
        .key("home-mark-breath")
        .transition(rune::Transition::none())
        .size(width, height)
        .shrink();
    let mut pulse = el()
        .key("home-mark-pulse")
        .transition(rune::Transition::none())
        .size(width, height);
    if s.visible && !s.reduce_motion() {
        breath = breath.looping(scale_spec);
        pulse = pulse.looping(opacity_spec);
    } else {
        pulse = pulse.opacity(rest_opacity);
    }
    breath.child(pulse.child(artwork))
}
