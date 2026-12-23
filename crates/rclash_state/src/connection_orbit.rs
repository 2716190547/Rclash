//! Shared connection animation. Both renderers sample the same continuous clock.
use rclash_core::layout as tk;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

pub const RUN_PERIOD: Duration = Duration::from_secs(45);
const SPIN_UP: f32 = 0.52;

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Idle,
    Starting,
    Running,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Pose {
    pub turns: f32,
    turns_per_sec: f32,
    pub scale: f32,
    breath: f32,
    pub alpha: f32,
}

pub struct ConnectionOrbit {
    phase: Phase,
    since: Instant,
    breath_origin: Instant,
    from: Pose,
}

impl ConnectionOrbit {
    pub fn new(now: Instant) -> Self {
        Self {
            phase: Phase::Idle,
            since: now,
            breath_origin: now,
            from: Pose {
                turns: 4. / 360.,
                turns_per_sec: 0.0,
                scale: 1.0,
                breath: 0.,
                alpha: tk::HOME_ORBIT_IDLE_ALPHA,
            },
        }
    }

    pub fn start(&mut self, now: Instant) {
        self.transition(Phase::Starting, now);
    }

    fn transition(&mut self, phase: Phase, now: Instant) {
        self.from = self.sample(now).0;
        self.phase = phase;
        self.since = now;
    }

    fn sample(&self, now: Instant) -> (Pose, bool) {
        let elapsed = now.duration_since(self.since).as_secs_f64();
        let (speed, scale, breath, alpha, duration) = match self.phase {
            Phase::Starting => (
                48. / 360.,
                1.024,
                0.016,
                tk::HOME_ORBIT_START_ALPHA,
                SPIN_UP,
            ),
            Phase::Running => (
                1. / RUN_PERIOD.as_secs_f32(),
                1.,
                0.016,
                tk::HOME_ORBIT_RUNNING_ALPHA,
                1.35,
            ),
            Phase::Idle => (0., 1., 0., tk::HOME_ORBIT_IDLE_ALPHA, 1.5),
        };
        let t = (elapsed as f32 / duration).min(1.0);
        // Quintic ease-in-out has zero acceleration and jerk at both ends
        // when used to blend angular velocity.
        let blend = (t.powi(3) * (10. + t * (-15. + 6. * t))).clamp(0., 1.);
        let mix = |a: f32, b: f32| {
            if t >= 1. {
                b
            } else {
                a + (b - a) * blend
            }
        };
        // Integrate smoothstep velocity so dropped frames never change the stopping angle.
        let tail = duration * t * (1. - t.powi(3) * (2.5 - t * (3. - t)));
        let turns = self.from.turns
            + (elapsed * speed as f64).fract() as f32
            + (self.from.turns_per_sec - speed) * tail;
        let pose = Pose {
            turns: turns.rem_euclid(1.0),
            turns_per_sec: mix(self.from.turns_per_sec, speed),
            scale: mix(self.from.scale, scale),
            breath: mix(self.from.breath, breath),
            alpha: mix(self.from.alpha, alpha),
        };
        let changing = t < 1.0 && (self.phase != Phase::Idle || self.from.turns_per_sec > 0.0);
        (pose, changing)
    }

    pub fn advance(&mut self, phase: Phase, now: Instant, reduce: bool) -> (Pose, bool) {
        // A fast connection can finish before the first frame after a click.
        let spinning_up =
            self.phase == Phase::Starting && now.duration_since(self.since).as_secs_f32() < SPIN_UP;
        if reduce {
            *self = Self::new(now);
            let mut pose = self.from;
            pose.alpha = match phase {
                Phase::Idle => tk::HOME_ORBIT_IDLE_ALPHA,
                Phase::Starting => tk::HOME_ORBIT_START_ALPHA,
                Phase::Running => tk::HOME_ORBIT_RUNNING_ALPHA,
            };
            return (pose, false);
        } else if phase != self.phase && !(spinning_up && phase == Phase::Running) {
            self.transition(phase, now);
        }
        // Keep a single oscillator across all phases. Blend its amplitude, so
        // starting and stopping do not reset the scale or its rate of change.
        let (mut pose, changing) = self.sample(now);
        let seconds = (now.duration_since(self.breath_origin).as_secs_f64() % 6.) as f32;
        pose.scale += pose.breath * (TAU * seconds / 6.).sin();
        (pose, changing)
    }

    /// Offset from the trough of the six-second breathing cycle.
    pub fn breath_elapsed(&self, now: Instant) -> f64 {
        (now.duration_since(self.breath_origin).as_secs_f64() + 1.5) % 6.
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_start_coasts_to_running_then_stops_without_a_jump() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut orbit = ConnectionOrbit::new(start);
        orbit.start(start);
        let early = orbit.advance(Phase::Running, at(60), false).0;
        let peak = orbit.advance(Phase::Running, at(520), false).0;
        let running = orbit.advance(Phase::Running, at(2200), false).0;
        assert!(early.turns_per_sec > 0. && early.turns_per_sec < running.turns_per_sec);
        assert!(running.turns_per_sec < peak.turns_per_sec);
        let stopping = orbit.advance(Phase::Idle, at(2200), false).0;
        assert_eq!(running.turns, stopping.turns);
        assert_eq!(running.scale, stopping.scale);
        assert_eq!(running.turns_per_sec, stopping.turns_per_sec);
        let coast = orbit.advance(Phase::Idle, at(2950), false).0;
        assert!(coast.turns_per_sec > 0. && coast.turns_per_sec < stopping.turns_per_sec);
        let (end, changing) = orbit.advance(Phase::Idle, at(3700), false);
        assert!(!changing);
        assert_eq!(end.scale, 1.);
        assert_eq!(end.turns_per_sec, 0.);
        assert_eq!(
            orbit.advance(Phase::Idle, at(8100), false).0.turns,
            end.turns
        );
        let (still, changing) = orbit.advance(Phase::Running, at(8300), true);
        assert!(!changing);
        assert_eq!(still.turns_per_sec, 0.);
        assert_eq!(still.alpha, tk::HOME_ORBIT_RUNNING_ALPHA);
    }
}
