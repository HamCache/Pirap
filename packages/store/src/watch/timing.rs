use std::time::{Duration, Instant, SystemTime};

use super::layout::GitActivity;

pub(super) const POLL: Duration = Duration::from_millis(20);
pub(super) const HEARTBEAT: Duration = Duration::from_secs(30);

const QUIET: Duration = Duration::from_millis(100);
const QUIET_BETWEEN_STEPS: Duration = Duration::from_millis(500);
const LONGEST_WAIT: Duration = Duration::from_millis(600);
const LONGEST_WAIT_FOR_GIT: Duration = Duration::from_secs(30);
const CLOCK_NOISE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy)]
pub(super) struct Pending {
    since: Instant,
    calm_since: Instant,
    last_change: Instant,
}

impl Pending {
    pub(super) fn starting(now: Instant) -> Self {
        Self {
            since: now,
            calm_since: now,
            last_change: now,
        }
    }

    pub(super) fn touch(&mut self, now: Instant) {
        self.last_change = now;
    }

    pub(super) fn observe(&mut self, now: Instant, activity: GitActivity) {
        match activity {
            GitActivity::Idle => {}
            GitActivity::BetweenSteps | GitActivity::InAStep => self.calm_since = now,
            GitActivity::Writing => {
                self.calm_since = now;
                self.last_change = now;
            }
        }
    }

    pub(super) fn is_due(&self, now: Instant, activity: GitActivity) -> bool {
        let quiet = now.duration_since(self.last_change);
        let waited = now.duration_since(self.since);
        let calm = now.duration_since(self.calm_since);
        match activity {
            GitActivity::Idle => quiet >= QUIET || calm >= LONGEST_WAIT,
            GitActivity::BetweenSteps => {
                quiet >= QUIET_BETWEEN_STEPS || waited >= LONGEST_WAIT_FOR_GIT
            }
            GitActivity::InAStep | GitActivity::Writing => waited >= LONGEST_WAIT_FOR_GIT,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SleepDetector {
    awake_time: Instant,
    wall_time: SystemTime,
}

impl SleepDetector {
    pub(super) fn starting(awake_time: Instant, wall_time: SystemTime) -> Self {
        Self {
            awake_time,
            wall_time,
        }
    }

    pub(super) fn has_slept(&mut self, awake_time: Instant, wall_time: SystemTime) -> bool {
        let awake = awake_time.duration_since(self.awake_time);
        let passed = wall_time.duration_since(self.wall_time).unwrap_or_default();
        *self = Self::starting(awake_time, wall_time);
        passed > awake + CLOCK_NOISE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_wait_for_quiet_but_not_forever() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut pending = Pending::starting(start);
        assert!(!pending.is_due(at(99), GitActivity::Idle));
        assert!(pending.is_due(at(100), GitActivity::Idle));
        for millis in (50..600).step_by(50) {
            pending.touch(at(millis));
            assert!(!pending.is_due(at(millis), GitActivity::Idle));
        }
        assert!(pending.is_due(at(600), GitActivity::Idle));
    }

    #[test]
    fn a_working_git_is_waited_for_longer() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let pending = Pending::starting(start);
        assert!(!pending.is_due(at(499), GitActivity::BetweenSteps));
        assert!(pending.is_due(at(500), GitActivity::BetweenSteps));
        for working in [GitActivity::InAStep, GitActivity::Writing] {
            assert!(!pending.is_due(at(29_999), working));
            assert!(pending.is_due(at(30_000), working));
        }
    }

    #[test]
    fn a_long_checkout_gets_its_quiet_time_after_the_lock_is_gone() {
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        let mut pending = Pending::starting(start);
        pending.observe(at(3_000), GitActivity::Writing);
        assert!(!pending.is_due(at(3_099), GitActivity::Idle));
        assert!(pending.is_due(at(3_100), GitActivity::Idle));
        pending.observe(at(4_000), GitActivity::BetweenSteps);
        pending.touch(at(4_000));
        assert!(!pending.is_due(at(4_099), GitActivity::Idle));
    }

    #[test]
    fn a_sleep_shows_as_wall_time_without_awake_time() {
        let (awake, wall) = (Instant::now(), SystemTime::now());
        let mut detector = SleepDetector::starting(awake, wall);
        let half_a_minute = Duration::from_secs(30);
        assert!(!detector.has_slept(awake + half_a_minute, wall + half_a_minute));
        let an_hour = Duration::from_secs(3600);
        assert!(detector.has_slept(awake + half_a_minute * 2, wall + an_hour));
        assert!(!detector.has_slept(awake + half_a_minute * 3, wall + an_hour + half_a_minute));
    }
}
