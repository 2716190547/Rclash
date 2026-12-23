//! Rune rendering for the shared dashboard artwork.
use crate::{
    shell::tk,
    ui::{self, Morph, Palette},
};
use rclash_state::{
    connection_mark::{lettering, outline, Segment},
    connection_orbit::{ConnectionOrbit, Phase, Pose, RUN_PERIOD},
};
use rune::{el, icon, Curve, El, Icon, LoopSpec, OwnedIcon, Path, Shape};
use std::{f32::consts::TAU, time::Instant};

static PETALS: Icon = Icon::svg(
    "home-petals",
    include_str!("../../../assets/brand/home-petals.svg"),
);

pub(super) struct Artwork {
    orbit: ConnectionOrbit,
    pose: Pose,
    looping: bool,
    breath_delay: f64,
    mark: Morph,
    letters: Option<([u8; 2], OwnedIcon)>,
    previous: Option<OwnedIcon>,
    swap_ms: u64,
    swap: f32,
}

impl Default for Artwork {
    fn default() -> Self {
        let now = Instant::now();
        let mut orbit = ConnectionOrbit::new(now);
        let pose = orbit.advance(Phase::Idle, now, false).0;
        Self {
            orbit,
            pose,
            looping: false,
            breath_delay: 0.,
            mark: Morph::default(),
            letters: None,
            previous: None,
            swap_ms: 0,
            swap: 1.,
        }
    }
}

impl Artwork {
    pub fn unmount(&mut self) {
        // A remounted Rune loop starts at zero. Sample a fresh base angle.
        self.looping = false;
    }

    pub fn start(&mut self) {
        self.orbit.start(Instant::now());
    }

    /// Only the ramps need application frames. Once settled, keep the base
    /// angle fixed while Rune rotates the cached glyph on its own clock.
    pub fn step(
        &mut self,
        phase: Phase,
        code: Option<[u8; 2]>,
        ms: u64,
        animate: bool,
    ) -> (bool, bool) {
        let (pose, changing) = self.orbit.advance(phase, Instant::now(), !animate);
        let looping = animate && !changing && self.orbit.phase() == Phase::Running;
        let mut changed = self.looping != looping;
        if !looping || !self.looping {
            changed |= self.pose != pose;
            self.pose = pose;
            self.breath_delay = -self.orbit.breath_elapsed(Instant::now());
        }
        self.looping = looping;
        changed |= self.mark.step(code.is_some(), ms, animate);
        if let Some(cc) = code {
            if self.letters.as_ref().map(|(key, _)| *key) != Some(cc) {
                let glyph = OwnedIcon::svg(
                    format!("region-{}{}", cc[0] as char, cc[1] as char),
                    lettering(cc),
                );
                self.previous = self.letters.replace((cc, glyph)).map(|(_, glyph)| glyph);
                self.swap_ms = ms;
                changed = true;
            }
        } else if !self.mark.is_animating() {
            self.letters = None;
        }
        if !animate || code.is_none() {
            self.previous = None;
        }
        self.swap = if self.previous.is_some() {
            let t = (ms.saturating_sub(self.swap_ms) as f32 / 220.).min(1.);
            if t >= 1. {
                self.previous = None;
            }
            changed = true;
            1. - (1. - t).powi(3)
        } else {
            1.
        };
        (
            changed,
            changing || self.mark.is_animating() || self.previous.is_some(),
        )
    }

    pub fn orbit(&self, width: f32, height: f32, p: Palette) -> El {
        let size = tk::HOME_ORBIT_SIZE;
        let x = width - tk::HOME_ACTION_INSET - (tk::HERO_ACTION_SIZE + size) / 2.
            + tk::HOME_ORBIT_OFFSET_X;
        let y = (height - size) / 2. - tk::HOME_ORBIT_OFFSET_Y;
        let mut petals = icon(&PETALS, size)
            .key("home-petals")
            .color(ui::alpha(p.accent, self.pose.alpha))
            .icon_rotation(self.pose.turns * TAU);
        let mut layer = el()
            .key("home-orbit")
            .absolute(x, y)
            .size(size, size)
            .motion(rune::Spring::NONE);
        if self.looping {
            petals = petals.looping(LoopSpec::rotation(RUN_PERIOD.as_secs_f64()).fps(30.));
            layer = layer.looping(LoopSpec::scale(6., self.breath_delay, 0.984, 1.016).fps(12.));
        } else {
            layer = layer.scale(self.pose.scale).scale_motion(Curve::Instant);
        }
        layer.child(petals)
    }

    pub fn mark(&self, width: f32, p: Palette) -> El {
        let ratio = width / tk::HOME_MARK_W;
        let height = tk::HOME_HERO_H * ratio;
        let t = self.mark.value();
        let canvas = rune::canvas_with(move |dims, _| {
            let unit = dims[1] / tk::HOME_HERO_H;
            let point = |[x, y]: [f32; 2]| [x * unit, y * unit];
            let mark = outline(t);
            let tips = ui::color(p.accent.over(p.surface, tk::HOME_MARK_TIPS_ALPHA));
            let body = ui::color(p.accent.over(p.surface, tk::HOME_MARK_BODY_ALPHA));
            let mut shape = Shape::new();
            for (segments, ink) in [(&mark.shard[..], tips), (&mark.bridge[..], body)] {
                let mut path = Path::new();
                for segment in segments {
                    path = match *segment {
                        Segment::Move(end) => path.move_to(point(end)),
                        Segment::Line(end) => path.line_to(point(end)),
                        Segment::Quad(a, end) => path.quad_to(point(a), point(end)),
                        Segment::Cubic(a, b, end) => path.cubic_to(point(a), point(b), point(end)),
                    };
                }
                shape = shape.fill_path(&path.close(), ink);
            }
            shape.fill_path(
                &Path::arc(point(mark.center), unit * mark.radius, 0., TAU).close(),
                tips,
            )
        })
        .size(width, height);
        let mut mark = el().key("home-mark").size(width, height).child(canvas);
        let reveal = ui::smoothstep(0.36, 1., t);
        let glyph = |letters: &OwnedIcon, opacity: f32, scale: f32, dy: f32| {
            icon(letters.clone(), 40. * ratio)
                .key(letters.name().to_owned())
                .absolute(26.5 * ratio, (19. + 2. * (1. - reveal) + dy) * ratio)
                .motion(rune::Spring::NONE)
                .scale((0.92 + 0.08 * reveal) * scale)
                .color(ui::alpha(p.accent, reveal * opacity))
        };
        if let Some(prev) = &self.previous {
            mark = mark.child(glyph(
                prev,
                1. - self.swap,
                1. - 0.04 * self.swap,
                -3. * self.swap,
            ));
        }
        if let Some((_, current)) = &self.letters {
            mark = mark.child(glyph(
                current,
                self.swap,
                0.94 + 0.06 * self.swap,
                4. * (1. - self.swap),
            ));
        }
        mark
    }
}
