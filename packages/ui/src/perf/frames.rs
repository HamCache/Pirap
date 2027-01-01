use std::time::{Duration, Instant};

use gpui_kit::WindowId;
use gpui_kit::profiler::FrameEvent;

use super::NotMeasured;

const SIXTY_HERTZ: Duration = Duration::from_nanos(16_666_667);
const LATE: Duration = Duration::from_nanos(25_000_000);
const LONGEST_GAP: Duration = Duration::from_millis(500);
const SHARE_NEEDED: f64 = 0.8;
const TRAVEL_NEEDED: f64 = 0.9;
const TYPED_NEEDED: f64 = 0.9;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frames {
    pub work: Vec<Duration>,
    pub intervals: Vec<Duration>,
}

impl Frames {
    pub fn of_the_display(events: &[FrameEvent], window: WindowId) -> Self {
        let mut frames = Self::default();
        let mut drawn = None;
        let mut presented = None;
        for event in events {
            match event {
                FrameEvent::Draw(frame) if frame.window_id == window => drawn = Some(*frame),
                FrameEvent::Present(present) if present.window_id == window => {
                    if let Some(frame) = drawn.take() {
                        let work = frame.work(present.present_start);
                        frames
                            .work
                            .push(work.unwrap_or_else(|| frame.draw_duration()));
                    }
                    if let Some(before) = presented.replace(present.present_start) {
                        let interval = present.present_start.duration_since(before);
                        frames.intervals.push(interval);
                    }
                }
                FrameEvent::Draw(_) | FrameEvent::Present(_) => {}
            }
        }
        frames
    }

    fn check_pace(&self, scene: &'static str, length: Duration) -> Result<(), NotMeasured> {
        let wanted = length.as_secs_f64() / SIXTY_HERTZ.as_secs_f64();
        let drawn = self.work.len();
        let longest = self.intervals.iter().max().copied().unwrap_or_default();
        if (drawn as f64) < wanted * SHARE_NEEDED || longest > LONGEST_GAP {
            return Err(NotMeasured::TooFewFrames {
                scene,
                drawn,
                wanted: wanted as usize,
                longest,
            });
        }
        Ok(())
    }

    pub fn check_typing(
        &self,
        scene: &'static str,
        length: Duration,
        typed: usize,
        keys: usize,
    ) -> Result<(), NotMeasured> {
        self.check_pace(scene, length)?;
        if (typed as f64) < keys as f64 * TYPED_NEEDED {
            return Err(NotMeasured::HardlyTyped { scene, typed, keys });
        }
        Ok(())
    }

    pub fn check(
        &self,
        scene: &'static str,
        length: Duration,
        travelled: usize,
        rows: usize,
    ) -> Result<(), NotMeasured> {
        self.check_pace(scene, length)?;
        if (travelled as f64) < rows as f64 * TRAVEL_NEEDED {
            return Err(NotMeasured::HardlyScrolled {
                scene,
                travelled,
                rows,
            });
        }
        Ok(())
    }

    pub fn late_share(&self) -> f64 {
        let late = self.intervals.iter().filter(|gap| **gap > LATE).count();
        late as f64 / self.intervals.len().max(1) as f64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnswerOnScreen {
    pub took: Duration,
    pub stall: Duration,
}

impl AnswerOnScreen {
    pub fn new(arrived: Instant, shown: Instant, drawn: &[Instant]) -> Self {
        Self {
            took: shown.saturating_duration_since(arrived),
            stall: longest_gap(arrived, drawn),
        }
    }
}

pub fn longest_gap(since: Instant, drawn: &[Instant]) -> Duration {
    let pairs = drawn.iter().zip(drawn.iter().skip(1));
    pairs
        .filter(|(_, next)| **next > since)
        .map(|(before, next)| next.saturating_duration_since(*before))
        .max()
        .unwrap_or_default()
}

pub fn percentile(values: &[Duration], share: f64) -> Duration {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = (share * sorted.len() as f64).ceil() as usize;
    sorted
        .get(rank.saturating_sub(1))
        .copied()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn frames(count: usize, interval: u64) -> Frames {
        Frames {
            work: vec![Duration::from_millis(2); count],
            intervals: vec![Duration::from_millis(interval); count],
        }
    }

    #[test]
    fn a_full_second_of_frames_that_moved_the_list_counts() {
        assert_eq!(frames(60, 17).check("list", SECOND, 1000, 1000), Ok(()));
    }

    #[test]
    fn a_hidden_or_stopped_window_is_not_measured() {
        let too_few = |frames: Frames| {
            let checked = frames.check("list", SECOND, 1000, 1000);
            matches!(checked, Err(NotMeasured::TooFewFrames { .. }))
        };
        assert!(too_few(frames(0, 17)));
        assert!(too_few(frames(40, 17)));
        let mut stopped = frames(60, 17);
        stopped.intervals.push(Duration::from_secs(3));
        assert!(too_few(stopped));
    }

    #[test]
    fn a_list_that_did_not_move_is_not_measured() {
        let checked = frames(60, 17).check("list", SECOND, 899, 1000);
        assert!(matches!(checked, Err(NotMeasured::HardlyScrolled { .. })));
    }

    #[test]
    fn a_field_that_lost_keys_is_not_measured() {
        let typed = |keys| frames(60, 17).check_typing("field", SECOND, keys, 60);
        assert_eq!(typed(54), Ok(()));
        assert!(matches!(typed(53), Err(NotMeasured::HardlyTyped { .. })));
    }

    #[test]
    fn a_stall_counts_from_the_last_frame_before_the_answer() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let drawn = [at(0), at(300), at(317), at(400), at(420)];
        let answer = AnswerOnScreen::new(at(320), at(420), &drawn);
        assert_eq!(answer.took, Duration::from_millis(100));
        assert_eq!(answer.stall, Duration::from_millis(83));
    }

    #[test]
    fn a_frame_is_late_after_one_and_a_half_refreshes() {
        let mut some = frames(3, 17);
        some.intervals.push(Duration::from_millis(33));
        assert!((some.late_share() - 0.25).abs() < 1e-9);
        assert!(Frames::default().late_share().abs() < 1e-9);
    }

    #[test]
    fn a_percentile_uses_the_nearest_rank() {
        let values: Vec<_> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(percentile(&values, 0.95), Duration::from_millis(95));
        assert_eq!(percentile(&values, 1.), Duration::from_millis(100));
        assert_eq!(percentile(&[], 0.95), Duration::ZERO);
    }
}
