use std::sync::Arc;
use std::time::Duration;

use pirap_application::app_usage::{AppUsage, CpuPoint, UsageView};
use pirap_application::ports::UsageUnreadable;
use pirap_application::testing::{FakeUsage, ManualClock};
use pirap_domain::Timestamp;

struct Watched {
    clock: Arc<ManualClock>,
    process: Arc<FakeUsage>,
    usage: AppUsage,
}

fn watched() -> Watched {
    let clock = Arc::new(ManualClock::at(Timestamp::from_millis(1_000_000)));
    let process = Arc::new(FakeUsage::default());
    let usage = AppUsage::new(clock.clone(), process.clone());
    Watched {
        clock,
        process,
        usage,
    }
}

impl Watched {
    fn after_a_second_of_work(&mut self, worked_millis: u64) -> UsageView {
        self.clock.advance_millis(1000);
        self.process.work_millis(worked_millis);
        self.look()
    }

    fn look(&mut self) -> UsageView {
        self.usage.measure().expect("the fake tells what it uses")
    }
}

fn point(age_in_seconds: u64, percent_of_one_core: f64) -> CpuPoint {
    CpuPoint {
        age: Duration::from_secs(age_in_seconds),
        percent_of_one_core,
    }
}

#[test]
fn nothing_is_read_until_somebody_asks() {
    let mut app = watched();
    app.clock.advance_millis(30_000);
    assert_eq!(app.process.reads(), 0);
    app.look();
    assert_eq!(app.process.reads(), 1);
    app.usage.stop();
    app.clock.advance_millis(30_000);
    assert_eq!(app.process.reads(), 1);
}

#[test]
fn the_cpu_now_is_the_share_of_one_core_since_the_reading_before() {
    let mut app = watched();
    assert_eq!(app.look().cpu_percent_of_one_core, None);
    assert_eq!(
        app.after_a_second_of_work(70).cpu_percent_of_one_core,
        Some(7.0)
    );
    assert_eq!(
        app.after_a_second_of_work(2500).cpu_percent_of_one_core,
        Some(250.0)
    );
}

#[test]
fn two_readings_at_the_same_moment_make_no_cpu_value() {
    let mut app = watched();
    app.look();
    app.process.work_millis(10);
    let view = app.look();
    assert_eq!(view.cpu_percent_of_one_core, None);
    assert_eq!(view.cpu_last_minute, []);
}

#[test]
fn the_points_are_the_last_60_seconds_of_cpu() {
    let mut app = watched();
    app.look();
    app.after_a_second_of_work(500);
    for _ in 0..59 {
        app.after_a_second_of_work(100);
    }
    let view = app.after_a_second_of_work(200);
    assert_eq!(view.cpu_last_minute.len(), 61);
    assert_eq!(view.cpu_last_minute.first(), Some(&point(60, 50.0)));
    assert_eq!(view.cpu_last_minute.last(), Some(&point(0, 20.0)));
    let later = app.after_a_second_of_work(200);
    assert_eq!(later.cpu_last_minute.len(), 61);
    assert_eq!(later.cpu_last_minute.first(), Some(&point(60, 10.0)));
}

#[test]
fn the_time_the_tab_was_closed_is_not_counted_as_cpu_now() {
    let mut app = watched();
    app.look();
    app.after_a_second_of_work(400);
    app.usage.stop();
    app.clock.advance_millis(9_000);
    app.process.work_millis(9_000);
    let reopened = app.look();
    assert_eq!(reopened.cpu_percent_of_one_core, None);
    assert_eq!(reopened.cpu_last_minute, [point(9, 40.0)]);
    assert_eq!(
        app.after_a_second_of_work(30).cpu_percent_of_one_core,
        Some(3.0)
    );
}

#[test]
fn the_highest_memory_stays_after_the_memory_goes_down_and_the_tab_closes() {
    let mut app = watched();
    app.process.hold_bytes(212_000_000);
    app.look();
    app.usage.stop();
    app.process.hold_bytes(184_000_000);
    let view = app.look();
    assert_eq!(view.memory_bytes, 184_000_000);
    assert_eq!(view.highest_memory_bytes, 212_000_000);
}

#[test]
fn the_running_time_counts_from_the_start_of_the_app() {
    let mut app = watched();
    app.clock.advance_millis(8_048_000);
    assert_eq!(app.look().running_for, Duration::from_secs(8048));
}

#[test]
fn a_system_that_tells_nothing_gives_no_numbers() {
    let mut app = watched();
    app.process.stop_telling();
    assert_eq!(app.usage.measure(), Err(UsageUnreadable));
}
