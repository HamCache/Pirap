use std::ffi::OsString;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use pirap_store::AppFolder;
use pirap_ui::perf::{Measured, NotMeasured, Part, Plan, Probe, Served};
use serde_json::{Map, Value, json};

pub const OPTION: &str = "--perf";
pub const ONE_RUN: &str = "--perf-one-run";
const ON_SCREEN: &str = "--on-screen";
const ONLY_START: &str = "--only-start";
const REQUESTS: &str = "--requests";
const CONTENT: &str = "content";
const STARTS: usize = 5;
const NOT_MEASURED: u8 = 2;
const BIG_ANSWER: usize = 10_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    is_one_run: bool,
    plan: Plan,
    requests: Option<PathBuf>,
}

pub fn read(is_one_run: bool, arguments: impl Iterator<Item = OsString>) -> Option<Call> {
    let (mut is_on_screen, mut part) = (false, Part::Lists);
    let mut folders = Vec::new();
    for argument in arguments {
        match argument.to_str() {
            Some(ON_SCREEN) => is_on_screen = true,
            Some(ONLY_START) => part = Part::Start,
            Some(REQUESTS) => part = Part::Requests,
            Some(_) | None => folders.push(std::path::absolute(argument).ok()?),
        }
    }
    let mut folders = folders.into_iter();
    let plan = Plan {
        workspace: folders.next()?,
        is_on_screen,
        part,
    };
    let requests = folders.next();
    folders.next().is_none().then_some(Call {
        is_one_run,
        plan,
        requests,
    })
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
    let mut runs = vec![measure_the_lists(&call.plan)];
    if let Some(workspace) = call.requests {
        runs.push(measure_the_requests(&Plan {
            workspace,
            part: Part::Requests,
            ..call.plan
        }));
    }
    print_all(runs)
}

fn print_all(runs: Vec<Result<Rows, RunError>>) -> ExitCode {
    let mut measured = Rows::new();
    let mut code = ExitCode::SUCCESS;
    for run in runs {
        match run {
            Ok(rows) => measured.extend(rows),
            Err(error) => {
                eprintln!("perf: not measured: {error}");
                code = ExitCode::from(NOT_MEASURED);
            }
        }
    }
    println!("{}", Value::Object(measured));
    code
}

type Rows = Map<String, Value>;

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

fn measure_the_lists(plan: &Plan) -> Result<Rows, RunError> {
    let only_start = Plan {
        part: Part::Start,
        ..plan.clone()
    };
    let mut starts = Vec::new();
    for _ in 0..STARTS {
        let (start, _) = start_one(&only_start)?;
        starts.push(start);
    }
    let (start, printed) = start_one(plan)?;
    starts.push(start);
    let mut measured: Rows = serde_json::from_str(&printed)?;
    measured.insert("window_first_content".to_owned(), json!(starts));
    Ok(measured)
}

fn measure_the_requests(plan: &Plan) -> Result<Rows, RunError> {
    let (_, printed) = start_one(plan)?;
    Ok(serde_json::from_str(&printed)?)
}

fn start_one(plan: &Plan) -> Result<(f64, String), RunError> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(ONE_RUN).arg(&plan.workspace);
    if plan.is_on_screen {
        command.arg(ON_SCREEN);
    }
    command.args(match plan.part {
        Part::Start => Some(ONLY_START),
        Part::Lists => None,
        Part::Requests => Some(REQUESTS),
    });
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
        serve_a_big_answer,
    };
    pirap_ui::perf::run(
        crate::backend(folder),
        plan,
        probe,
        || println!("{CONTENT}"),
        report,
    );
}

fn report(result: Result<Measured, NotMeasured>) -> i32 {
    match result {
        Ok(measured) => {
            if let Some(rows) = rows_of(measured) {
                println!("{rows}");
            }
            0
        }
        Err(error) => {
            eprintln!("perf: {error}");
            NOT_MEASURED.into()
        }
    }
}

fn rows_of(measured: Measured) -> Option<Value> {
    match measured {
        Measured::Start => None,
        Measured::Lists {
            frame_in_ms,
            memory_in_megabytes,
            idle_cpu_in_percent,
        } => Some(json!({
            "window_frame": frame_in_ms,
            "window_memory": [memory_in_megabytes],
            "window_idle_cpu": idle_cpu_in_percent,
        })),
        Measured::Requests {
            tabs_frame_in_ms,
            typing_frame_in_ms,
            answer_in_ms,
            answer_stall_in_ms,
        } => Some(json!({
            "window_tabs_50_frame": tabs_frame_in_ms,
            "window_typing_frame": typing_frame_in_ms,
            "window_answer_10mb": answer_in_ms,
            "window_answer_10mb_stall": answer_stall_in_ms,
        })),
    }
}

fn serve_a_big_answer() -> Option<Served> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    let address = listener.local_addr().ok()?;
    let (tell, arrived) = channel();
    std::thread::spawn(move || {
        let body = big_json(BIG_ANSWER);
        for visitor in listener.incoming().flatten() {
            if let Err(error) = answer(visitor, &body, &tell) {
                eprintln!("perf: the local server: {error}");
            }
        }
    });
    Some(Served {
        url: format!("http://{address}/items"),
        arrived,
    })
}

fn answer(visitor: TcpStream, body: &str, tell: &Sender<Instant>) -> std::io::Result<()> {
    let mut reader = BufReader::new(visitor);
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let line = line.trim().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(written) = line.strip_prefix("content-length:") {
            length = written.trim().parse().unwrap_or(0);
        }
    }
    std::io::copy(&mut reader.by_ref().take(length), &mut std::io::sink())?;
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut visitor = reader.into_inner();
    visitor.write_all(head.as_bytes())?;
    visitor.write_all(body.as_bytes())?;
    let _ = tell.send(Instant::now());
    Ok(())
}

fn big_json(length: usize) -> String {
    let mut text = String::from("[");
    for number in 0.. {
        let item = json!({
            "id": number,
            "name": format!("Item {number}"),
            "is_sold": number % 3 == 0,
            "price": f64::from(number) / 4.,
            "tags": ["home", "garden"],
            "owner": {"email": format!("owner-{number}@example.test"), "city": null},
        });
        text.push_str(&item.to_string());
        if text.len() >= length {
            break;
        }
        text.push(',');
    }
    text.push(']');
    text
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
        assert!(!hidden.is_on_screen && hidden.part == Part::Lists);
        let shown = call(&["/work/shop", "--on-screen"]).expect("a folder was given");
        assert!(shown.plan.is_on_screen);
        assert_eq!(call(&["--on-screen"]), None);
    }

    #[test]
    fn the_second_folder_holds_the_requests() {
        let both = call(&["/work/shop", "/work/requests"]).expect("two folders were given");
        assert_eq!(both.plan.workspace, PathBuf::from("/work/shop"));
        assert_eq!(both.requests, Some(PathBuf::from("/work/requests")));
        assert_eq!(call(&["/a", "/b", "/c"]), None);
        let one_run = call(&["/work/requests", "--requests"]).expect("a folder was given");
        assert_eq!(one_run.plan.part, Part::Requests);
    }

    #[test]
    fn the_local_server_gives_ten_megabytes_of_json_and_says_when() {
        let served = serve_a_big_answer().expect("a server on this computer");
        let address = served.url.trim_start_matches("http://");
        let address = address.trim_end_matches("/items");
        let asked = Instant::now();
        let mut visit = TcpStream::connect(address).expect("the server listens");
        visit
            .write_all(b"POST /items HTTP/1.1\r\nContent-Length: 3\r\n\r\nabc")
            .expect("the request goes out");
        let mut got = String::new();
        visit.read_to_string(&mut got).expect("the answer comes");
        let (_, body) = got.split_once("\r\n\r\n").expect("a head and a body");
        assert!((BIG_ANSWER..BIG_ANSWER + 1000).contains(&body.len()));
        let items: Value = serde_json::from_str(body).expect("the body is JSON");
        assert!(items.as_array().is_some_and(|items| items.len() > 1000));
        let arrived = served.arrived.recv().expect("the server tells when");
        assert!(arrived > asked);
    }

    #[test]
    fn a_run_that_failed_keeps_the_rows_of_the_others() {
        let rows = Rows::from_iter([("window_frame".to_owned(), json!([1.]))]);
        assert_eq!(print_all(vec![Ok(rows.clone())]), ExitCode::SUCCESS);
        let failed = print_all(vec![Ok(rows), Err(RunError::NoContent)]);
        assert_eq!(failed, ExitCode::from(NOT_MEASURED));
    }

    #[test]
    fn what_was_not_measured_ends_with_two() {
        assert_eq!(report(Err(NotMeasured::DebugBuild)), 2);
        assert_eq!(report(Ok(Measured::Start)), 0);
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
