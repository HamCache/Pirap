use std::ffi::OsStr;
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use pirap_application::ports::UsageReader as _;
use pirap_store::SystemUsage;
use pirap_ui::screens::request::{DrawSvg, DrawnSvg, LARGEST_SVG, draw_svg};
use rustix::process::{Signal, getpid, kill_process};

pub const OPTION: &str = "--draw-svg";

const LONGEST_DRAWING: Duration = Duration::from_secs(10);
const MOST_MEMORY: u64 = 1024 * 1024 * 1024;
const BETWEEN_LOOKS: Duration = Duration::from_millis(20);
const LONGEST_WAIT: Duration = Duration::from_secs(12);
const LARGEST_ANSWER: u64 = 64 * 1024 * 1024;
const WHERE_FONTS_ARE: &str = "HOME";
const SIDE: usize = size_of::<f32>();

pub fn draw_for_the_app() -> ExitCode {
    match answer_the_app() {
        Some(()) => ExitCode::SUCCESS,
        None => ExitCode::FAILURE,
    }
}

fn answer_the_app() -> Option<()> {
    let started = Instant::now();
    thread::Builder::new()
        .name("svg-limits".to_owned())
        .spawn(move || end_when_it_is_too_much(started))
        .ok()?;
    let mut svg = Vec::new();
    let most = LARGEST_SVG as u64 + 1;
    io::stdin().take(most).read_to_end(&mut svg).ok()?;
    let drawn = draw_svg(svg)?;
    let mut output = io::stdout().lock();
    output.write_all(&drawn.width.to_le_bytes()).ok()?;
    output.write_all(&drawn.height.to_le_bytes()).ok()?;
    output.write_all(&drawn.png).ok()?;
    output.flush().ok()
}

fn end_when_it_is_too_much(started: Instant) {
    let usage = SystemUsage::default();
    loop {
        let is_small = usage
            .read()
            .is_ok_and(|now| now.memory_bytes <= MOST_MEMORY);
        if !is_small || started.elapsed() > LONGEST_DRAWING {
            let _ = kill_process(getpid(), Signal::KILL);
        }
        thread::sleep(BETWEEN_LOOKS);
    }
}

pub fn in_a_process_of_its_own() -> DrawSvg {
    let drawer = std::env::current_exe()
        .ok()
        .map(|program| Drawer::new(program, [OPTION], LONGEST_WAIT));
    Arc::new(move |svg| drawer.as_ref()?.draw(svg))
}

pub struct Drawer {
    program: PathBuf,
    arguments: Vec<String>,
    longest_wait: Duration,
    turn: Mutex<()>,
}

impl Drawer {
    pub fn new<const N: usize>(
        program: PathBuf,
        arguments: [&str; N],
        longest_wait: Duration,
    ) -> Self {
        Self {
            program,
            arguments: arguments.map(str::to_owned).to_vec(),
            longest_wait,
            turn: Mutex::new(()),
        }
    }

    pub fn draw(&self, svg: Vec<u8>) -> Option<DrawnSvg> {
        if svg.len() > LARGEST_SVG {
            return None;
        }
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let mut process = EndsWithUs(self.command().spawn().ok()?);
        let mut input = process.0.stdin.take()?;
        let output = process.0.stdout.take()?;
        let (tell, told) = channel();
        in_a_thread("write-svg", move || {
            let _ = input.write_all(&svg);
        })?;
        in_a_thread("read-drawn-svg", move || {
            let mut answer = Vec::new();
            let read = output.take(LARGEST_ANSWER + 1).read_to_end(&mut answer);
            let _ = tell.send(read.map(|_| answer));
        })?;
        let answer = told.recv_timeout(self.longest_wait).ok()?.ok()?;
        if answer.len() as u64 > LARGEST_ANSWER || !process.0.wait().ok()?.success() {
            return None;
        }
        read_answer(&answer)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(&self.arguments)
            .env_clear()
            .envs(std::env::vars_os().filter(|(name, _)| name == OsStr::new(WHERE_FONTS_ARE)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        command
    }
}

fn in_a_thread(name: &str, work: impl FnOnce() + Send + 'static) -> Option<()> {
    let thread = thread::Builder::new().name(name.to_owned());
    thread.spawn(work).ok().map(drop)
}

fn read_answer(answer: &[u8]) -> Option<DrawnSvg> {
    let (width, rest) = answer.split_first_chunk::<SIDE>()?;
    let (height, png) = rest.split_first_chunk::<SIDE>()?;
    let (width, height) = (f32::from_le_bytes(*width), f32::from_le_bytes(*height));
    let is_a_side = |side: f32| side.is_finite() && side > 0.;
    (is_a_side(width) && is_a_side(height)).then(|| DrawnSvg {
        png: png.to_vec(),
        width,
        height,
    })
}

struct EndsWithUs(Child);

impl Drop for EndsWithUs {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
