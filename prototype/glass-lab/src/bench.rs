use std::fmt;
use std::time::Duration;

use gpui_kit::WindowId;
use gpui_kit::profiler::FrameEvent;

pub const FRAME_LIMIT: Duration = Duration::from_micros(16_700);
const SIXTY_HERTZ: Duration = Duration::from_nanos(16_666_667);
const LATE_SHARE_LIMIT: f64 = 0.05;
const INTERVAL_LIMIT: Duration = Duration::from_micros(19_200);
const LONGEST_GAP: Duration = Duration::from_millis(500);
const FRAME_SHARE_NEEDED: f64 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Slow,
    TooFewFrames,
}

impl Verdict {
    pub fn exit_code(self) -> i32 {
        match self {
            Self::Pass => 0,
            Self::Slow => 1,
            Self::TooFewFrames => 2,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Samples {
    pub work: Vec<Duration>,
    pub intervals: Vec<Duration>,
    pub refresh: Option<Duration>,
}

impl Samples {
    pub fn from_events(events: &[FrameEvent], window: WindowId) -> Self {
        let mut samples = Self::default();
        let mut drawn = None;
        let mut presented = None;
        for event in events {
            match event {
                FrameEvent::Draw(frame) if frame.window_id == window => {
                    samples.refresh = frame.refresh_interval.or(samples.refresh);
                    drawn = Some(*frame);
                }
                FrameEvent::Present(present) if present.window_id == window => {
                    if let Some(frame) = drawn.take() {
                        let work = frame
                            .work(present.present_start)
                            .unwrap_or_else(|| frame.draw_duration());
                        samples.work.push(work);
                    }
                    if let Some(previous) = presented.replace(present.present_start) {
                        samples
                            .intervals
                            .push(present.present_start.duration_since(previous));
                    }
                }
                FrameEvent::Draw(_) | FrameEvent::Present(_) => {}
            }
        }
        samples
    }
}

#[derive(Debug, Clone)]
pub struct Report {
    pub frames: usize,
    pub work_p50: Duration,
    pub work_p95: Duration,
    pub work_max: Duration,
    pub interval_p95: Duration,
    pub late_share: f64,
    pub refresh: Duration,
    pub verdict: Verdict,
}

impl Report {
    pub fn new(samples: &Samples, length: Duration) -> Self {
        let refresh = samples.refresh.unwrap_or(SIXTY_HERTZ).min(SIXTY_HERTZ);
        let frames = samples.work.len();
        let late = samples
            .intervals
            .iter()
            .filter(|interval| **interval > SIXTY_HERTZ.mul_f64(1.5))
            .count();
        let late_share = late as f64 / samples.intervals.len().max(1) as f64;
        let work_p95 = percentile(&samples.work, 0.95);
        let expected = length.as_secs_f64() / SIXTY_HERTZ.as_secs_f64();
        let interval_p95 = percentile(&samples.intervals, 0.95);
        let longest_gap = percentile(&samples.intervals, 1.);
        let slow = work_p95 > FRAME_LIMIT
            || interval_p95 > INTERVAL_LIMIT
            || late_share > LATE_SHARE_LIMIT;
        let verdict = if longest_gap > LONGEST_GAP {
            Verdict::TooFewFrames
        } else if slow {
            Verdict::Slow
        } else if (frames as f64) < expected * FRAME_SHARE_NEEDED {
            Verdict::TooFewFrames
        } else {
            Verdict::Pass
        };
        Self {
            frames,
            work_p50: percentile(&samples.work, 0.5),
            work_p95,
            work_max: percentile(&samples.work, 1.),
            interval_p95,
            late_share,
            refresh,
            verdict,
        }
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.;
        write!(
            f,
            "{:?}: {} frames, work per frame p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms (limit {:.1} ms), \
             time between frames p95 {:.2} ms (limit {:.1} ms), late frames {:.2}% (limit {:.0}%), display refresh {:.2} ms",
            self.verdict,
            self.frames,
            ms(self.work_p50),
            ms(self.work_p95),
            ms(self.work_max),
            ms(FRAME_LIMIT),
            ms(self.interval_p95),
            ms(INTERVAL_LIMIT),
            self.late_share * 100.,
            LATE_SHARE_LIMIT * 100.,
            ms(self.refresh),
        )
    }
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

    const LENGTH: Duration = Duration::from_secs(1);

    fn samples(work_ms: u64, interval_ms: u64, frames: usize) -> Samples {
        Samples {
            work: vec![Duration::from_millis(work_ms); frames],
            intervals: vec![Duration::from_millis(interval_ms); frames],
            refresh: None,
        }
    }

    #[test]
    fn percentile_uses_the_nearest_rank() {
        let values: Vec<_> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(percentile(&values, 0.95), Duration::from_millis(95));
        assert_eq!(percentile(&values, 1.), Duration::from_millis(100));
        assert_eq!(percentile(&[], 0.95), Duration::ZERO);
    }

    #[test]
    fn fast_frames_pass() {
        assert_eq!(
            Report::new(&samples(4, 17, 60), LENGTH).verdict,
            Verdict::Pass
        );
    }

    #[test]
    fn slow_work_fails() {
        assert_eq!(
            Report::new(&samples(17, 17, 60), LENGTH).verdict,
            Verdict::Slow
        );
    }

    #[test]
    fn missed_refreshes_fail_even_when_the_work_is_short() {
        assert_eq!(
            Report::new(&samples(2, 33, 40), LENGTH).verdict,
            Verdict::Slow
        );
    }

    #[test]
    fn a_steady_rate_below_sixty_fails() {
        assert_eq!(
            Report::new(&samples(4, 24, 41), LENGTH).verdict,
            Verdict::Slow
        );
    }

    #[test]
    fn a_long_gap_is_not_a_pass() {
        let mut gap = samples(4, 17, 60);
        gap.intervals.push(Duration::from_secs(8));
        assert_eq!(Report::new(&gap, LENGTH).verdict, Verdict::TooFewFrames);
    }

    #[test]
    fn missing_a_third_of_the_frames_is_not_a_pass() {
        assert_eq!(
            Report::new(&samples(4, 17, 40), LENGTH).verdict,
            Verdict::TooFewFrames
        );
    }

    #[test]
    fn a_hidden_window_is_not_a_pass() {
        assert_eq!(
            Report::new(&samples(1, 17, 5), LENGTH).verdict,
            Verdict::TooFewFrames
        );
    }
}
