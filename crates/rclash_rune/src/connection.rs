//! Rune rendering for the shared dashboard artwork.
use crate::Client;
use crate::{
    shell::tk,
    ui::{self, motion, Palette},
};
use rclash_core::models::EndpointHealth;
use rclash_state::{
    connection_mark::{lettering, outline, Segment},
    connection_orbit::{Phase, RUN_PERIOD, START_PERIOD},
    managed::HostCommand,
};
use rune::{el, icon, El, Icon, LoopSpec, OwnedIcon, Path};
use std::f32::consts::TAU;

static PETALS: Icon = Icon::svg(
    "home-petals",
    include_str!("../../../assets/brand/home-petals.svg"),
);

impl Client {
    pub(super) fn power_state(&self) -> ui::PowerButtonState {
        let pending = self.local.session.pending_command();
        // A stop request reverses the motion immediately. If it fails, the
        // next health snapshot (or the still-connected session) reverses it back.
        let stopping = matches!(pending, Some(HostCommand::Stop));
        let phase = if stopping {
            Phase::Idle
        } else if matches!(self.session.health, EndpointHealth::Connected) {
            Phase::Running
        } else if matches!(pending, Some(HostCommand::Start(_)))
            || matches!(self.session.health, EndpointHealth::Reconnecting)
        {
            Phase::Starting
        } else {
            Phase::Idle
        };
        ui::PowerButtonState {
            phase,
            stopping,
            animate: self.visible && !self.reduce_motion(),
        }
    }
}

pub(super) fn orbit(state: ui::PowerButtonState, p: Palette) -> El {
    let size = tk::HOME_ORBIT_SIZE;
    let offset = (tk::HERO_ACTION_SIZE - size) / 2.;
    let (alpha, period) = match state.phase {
        Phase::Starting => (tk::HOME_ORBIT_START_ALPHA, START_PERIOD),
        Phase::Running => (tk::HOME_ORBIT_RUNNING_ALPHA, RUN_PERIOD),
        Phase::Idle => (tk::HOME_ORBIT_IDLE_ALPHA, RUN_PERIOD),
    };
    // Rune retimes a persistent rotation without losing its angle. Freeze
    // only the icon clock at rest so the parent can still fade to idle.
    let rotating = state.animate && state.phase != Phase::Idle;
    let petals = icon(&PETALS, size)
        .key("home-petals")
        .transition(rune::Transition::none())
        .color(ui::color(p.accent))
        .looping(LoopSpec::rotation(period.as_secs_f64()))
        .time_scale(f32::from(rotating))
        .inert();
    el().key("home-orbit")
        .opacity(alpha)
        .opacity_motion(motion::MORPH)
        .absolute(
            offset + tk::HOME_ORBIT_OFFSET_X,
            offset - tk::HOME_ORBIT_OFFSET_Y,
        )
        .size(size, size)
        .center()
        .inert()
        .transition(rune::Transition::none())
        .child(petals)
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
                .reflow_motion(motion::MORPH)
                .shape_between_morph(
                    [],
                    goal,
                    motion::MORPH,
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
