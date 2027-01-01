#![cfg(target_os = "macos")]

use std::hint::black_box;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pirap_application::app_usage::{AppUsage, MEASURE_EVERY, UsageView};
use pirap_application::ports::Clock;
use pirap_domain::Timestamp;
use pirap_store::SystemUsage;

const BUSY_FOR: Duration = Duration::from_secs(5);
const BALLAST_BYTES: usize = 128 * 1024 * 1024;

struct WallClock;

impl Clock for WallClock {
    fn now(&self) -> Timestamp {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("now is after 1970");
        Timestamp::from_millis(i64::try_from(since.as_millis()).expect("now fits"))
    }
}

fn ps(column: &str) -> String {
    let process = std::process::id().to_string();
    let printed = Command::new("ps")
        .args(["-o", column, "-p", &process])
        .output()
        .expect("ps runs");
    String::from_utf8(printed.stdout)
        .expect("ps prints text")
        .trim()
        .to_owned()
}

fn cpu_time_by_ps() -> Duration {
    let seconds = ps("time=").split(':').fold(0.0, |total, part| {
        total * 60.0 + part.parse::<f64>().expect("ps prints numbers")
    });
    Duration::from_secs_f64(seconds)
}

fn memory_by_ps() -> f64 {
    let kibibytes: f64 = ps("rss=").parse().expect("ps prints a number");
    kibibytes * 1024.0
}

fn work_for(time: Duration) {
    let started = Instant::now();
    let mut sum = 0_u64;
    while started.elapsed() < time {
        sum = black_box(sum.wrapping_add(1));
    }
}

fn look(usage: &mut AppUsage) -> UsageView {
    usage
        .measure()
        .expect("this system tells what the app uses")
}

fn average_cpu(views: &[UsageView]) -> f64 {
    let (mut worked, mut watched) = (0.0, 0.0);
    for pair in views.windows(2) {
        let seconds = (pair[1].running_for - pair[0].running_for).as_secs_f64();
        let percent = pair[1]
            .cpu_percent_of_one_core
            .expect("a second reading has a cpu value");
        worked += percent * seconds;
        watched += seconds;
    }
    worked / watched
}

#[test]
fn a_busy_app_reports_the_cpu_and_memory_that_ps_reports() {
    let ballast = black_box(vec![1_u8; BALLAST_BYTES]);
    let mut usage = AppUsage::new(Arc::new(WallClock), Arc::new(SystemUsage::default()));

    let cpu_before = cpu_time_by_ps();
    let started = Instant::now();
    let mut views = vec![look(&mut usage)];
    while started.elapsed() < BUSY_FOR {
        work_for(MEASURE_EVERY);
        views.push(look(&mut usage));
    }
    let cpu_after = cpu_time_by_ps();
    let by_ps = (cpu_after - cpu_before).as_secs_f64() * 100.0 / started.elapsed().as_secs_f64();

    let told = average_cpu(&views);
    assert!(
        (told - by_ps).abs() <= 10.0,
        "told {told:.1}% of one core, ps says {by_ps:.1}%"
    );

    let told_before = look(&mut usage);
    let by_ps = memory_by_ps();
    let told_after = look(&mut usage);
    let low = told_before.memory_bytes.min(told_after.memory_bytes) as f64;
    let high = told_before.memory_bytes.max(told_after.memory_bytes) as f64;
    assert!(
        low <= by_ps * 1.1 && high >= by_ps * 0.9,
        "told {low} to {high} bytes, ps says {by_ps}"
    );
    assert!(told_after.highest_memory_bytes >= told_after.memory_bytes);
    black_box(ballast);
}
