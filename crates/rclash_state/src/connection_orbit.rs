//! Shared connection timings for Rune.
use std::time::Duration;

pub const START_PERIOD: Duration = Duration::from_millis(7500);
pub const RUN_PERIOD: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Idle,
    Starting,
    Running,
}
