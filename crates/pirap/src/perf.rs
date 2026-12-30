use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Read as _};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use pirap_store::AppFolder;
use pirap_ui::perf::{Measured, NotMeasured, Plan, Probe};
use serde_json::{Value, json};

pub const OPTION: &str = "--perf";
pub const ONE_RUN: &str = "--perf-one-run";
const ON_SCREEN: &str = "--on-screen";
const ONLY_START: &str = "--only-start";
const CONTENT: &str = "content";
const STARTS: usize = 5;
const NOT_MEASURED: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    is_one_run: bool,
    plan: Plan,
}

pub fn read(is_one_run: bool, arguments: impl Iterator<Item = OsString>) -> Option<Call> {
    let mut plan = Plan {
        workspace: PathBuf::new(),
        is_on_screen: false,
        stops_at_content: false,
    };
    for argument in arguments {
        match argument.to_str() {
            Some(ON_SCREEN) => plan.is_on_screen = true,
            Some(ONLY_START) => plan.stops_at_content = true,
            Some(_) | None => plan.workspace = std::path::absolute(argument).ok()?,
        }
    }
    let has_folder = !plan.workspace.as_os_str().is_empty();
    has_folder.then_some(Call { is_one_run, plan })
}

pub fn run(call: Call) -> ExitCode {
    if std::env::var_os(AppFolder::VARIABLE).is_none() {
        eprintln!(
            "perf: set {} to a throwaway folder, so your own settings stay as they are",
            AppFolder::VARIABLE
        );
        return ExitCode::from(NOT_MEASURED);
    }
    if call.is_one_run {
        one_run(call.plan);
        return ExitCode::from(NOT_MEASURED);
    }
    match measure(&call.plan) {
        Ok(measured) => {
            println!("{measured}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("perf: not measured: {error}");
            ExitCode::from(NOT_MEASURED)
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum RunError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("a run ended with {0}")]
    Failed(std::process::ExitStatus),
    #[error("a run drew no content")]
    NoContent,
}

fn measure(plan: &Plan) -> Result<Value, RunError> {
    let mut starts = Vec::new();
    for _ in 0..STARTS {
        let (start, _) = start_one(plan, true)?;
        starts.push(start);
    }
    let (start, printed) = start_one(plan, false)?;
    starts.push(start);
    let mut measured: Value = serde_json::from_str(&printed)?;
    measured["window_first_content"] = json!(starts);
    Ok(measured)
}

fn start_one(plan: &Plan, stops_at_content: bool) -> Result<(f64, String), RunError> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(ONE_RUN).arg(&plan.workspace);
    if plan.is_on_screen {
        command.arg(ON_SCREEN);
    }
    if stops_at_content {
        command.arg(ONLY_START);
    }
    let started = Instant::now();
    let mut child = command.stdout(Stdio::piped()).spawn()?;
    let output = child.stdout.take().ok_or(RunError::NoContent)?;
    let mut output = BufReader::new(output);
    let mut line = String::new();
    output.read_line(&mut line)?;
    let took = started.elapsed().as_secs_f64() * 1000.;
    let mut rest = String::new();
    output.read_to_string(&mut rest)?;
    let status = child.wait()?;
    if !status.success() {
        return Err(RunError::Failed(status));
    }
    if line.trim() != CONTENT {
        return Err(RunError::NoContent);
    }
    Ok((took, rest))
}

fn one_run(plan: Plan) {
    let Some(folder) = AppFolder::default_path() else {
        return;
    };
    let probe = Probe {
        memory_in_megabytes,
        cpu_time,
    };
    pirap_ui::perf::run(
        crate::backend(folder),
        plan,
        probe,
        || println!("{CONTENT}"),
        report,
    );
}

fn report(result: Result<Option<Measured>, NotMeasured>) -> i32 {
    match result {
        Ok(None) => 0,
        Ok(Some(measured)) => {
            let rows = json!({
                "window_frame": measured.frame_in_ms,
                "window_memory": [measured.memory_in_megabytes],
                "window_idle_cpu": measured.idle_cpu_in_percent,
            });
            println!("{rows}");
            0
        }
        Err(error) => {
            eprintln!("perf: {error}");
            NOT_MEASURED.into()
        }
    }
}

fn memory_in_megabytes() -> Option<f64> {
    let process = std::process::id().to_string();
    let resident = Command::new("ps")
        .args(["-o", "rss=", "-p", &process])
        .output()
        .ok()?;
    let kibibytes: f64 = String::from_utf8(resident.stdout)
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some(kibibytes * 1024. / 1_000_000.)
}

fn cpu_time() -> Duration {
    let used = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    used.try_into().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(arguments: &[&str]) -> Option<Call> {
        read(false, arguments.iter().map(OsString::from))
    }

    #[test]
    fn a_run_is_hidden_unless_it_is_asked_to_be_on_screen() {
        let hidden = call(&["/work/shop"]).expect("a folder was given").plan;
        assert_eq!(hidden.workspace, PathBuf::from("/work/shop"));
        assert!(!hidden.is_on_screen && !hidden.stops_at_content);
        let shown = call(&["/work/shop", "--on-screen"]).expect("a folder was given");
        assert!(shown.plan.is_on_screen);
        assert_eq!(call(&["--on-screen"]), None);
    }

    #[test]
    fn what_was_not_measured_ends_with_two() {
        assert_eq!(report(Err(NotMeasured::DebugBuild)), 2);
        assert_eq!(report(Ok(None)), 0);
    }

    #[test]
    fn the_cpu_time_moves_when_the_process_works() {
        let before = cpu_time();
        let started = Instant::now();
        while cpu_time() == before {
            assert!(started.elapsed() < Duration::from_secs(5));
        }
        assert!(memory_in_megabytes().is_some_and(|memory| memory > 1.));
    }
}
