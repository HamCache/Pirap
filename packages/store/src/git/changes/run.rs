use std::io::{self, PipeReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use pirap_application::ports::StopSwitch;
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};

pub(super) const POLL: Duration = Duration::from_millis(2);
const TIME_TO_END: Duration = Duration::from_secs(3);
const TIME_TO_READ_THE_REST: Duration = Duration::from_millis(500);
const MOST_KEPT: usize = 64 * 1024;
const LONGEST_LINE_IN_BRACKETS: usize = 4 * 1024;
const MOST_LINES_IN_BRACKETS: usize = 16;

pub(super) struct Ran {
    pub status: ExitStatus,
    pub was_stopped: bool,
    output: Tail,
}

impl Ran {
    pub(super) fn bytes(&self) -> &[u8] {
        &self.output.bytes
    }

    pub(super) fn readable(&self) -> String {
        self.output.readable()
    }

    pub(super) fn lines_in_brackets(&self) -> &[String] {
        &self.output.in_brackets
    }
}

pub(super) fn run(
    command: &mut Command,
    input: Vec<u8>,
    stop: &StopSwitch,
    limit: Option<Duration>,
    time_between_looks: Duration,
    meanwhile: &mut dyn FnMut(),
) -> io::Result<Ran> {
    let (reader, writer) = io::pipe()?;
    command
        .stdin(Stdio::piped())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .process_group(0);
    let mut child = command.spawn()?;
    command.stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(mut stdin) = child.stdin.take() {
        thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    let output = Output::follow(reader);
    let (status, was_stopped) = wait(&mut child, stop, limit, time_between_looks, meanwhile)?;
    Ok(Ran {
        status,
        was_stopped,
        output: output.end(),
    })
}

fn wait(
    child: &mut Child,
    stop: &StopSwitch,
    limit: Option<Duration>,
    time_between_looks: Duration,
    meanwhile: &mut dyn FnMut(),
) -> io::Result<(ExitStatus, bool)> {
    let group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
    let end = |signal| group.map(|group| kill_process_group(group, signal));
    let started = Instant::now();
    let mut asked: Option<Instant> = None;
    let mut status = None;
    let mut looked: Option<Instant> = None;
    loop {
        if status.is_none() {
            status = child.try_wait()?;
        }
        let is_group_left =
            asked.is_some() && group.is_some_and(|group| test_kill_process_group(group).is_ok());
        if let Some(status) = status
            && !is_group_left
        {
            return Ok((status, asked.is_some()));
        }
        let is_over = limit.is_some_and(|limit| started.elapsed() > limit);
        match asked {
            None if stop.is_stopped() || is_over => {
                end(Signal::TERM);
                asked = Some(Instant::now());
            }
            Some(asked) if asked.elapsed() > TIME_TO_END => {
                end(Signal::KILL);
                if let Some(status) = status {
                    return Ok((status, true));
                }
            }
            Some(_) | None => {}
        }
        if looked.is_none_or(|looked| looked.elapsed() >= time_between_looks) {
            meanwhile();
            looked = Some(Instant::now());
        }
        thread::sleep(POLL);
    }
}

struct Output {
    kept: Arc<Mutex<Tail>>,
    is_done: Receiver<()>,
}

#[derive(Default)]
struct Tail {
    bytes: Vec<u8>,
    is_cut: bool,
    line: Vec<u8>,
    in_brackets: Vec<String>,
}

impl Output {
    fn follow(mut reader: PipeReader) -> Self {
        let kept = Arc::new(Mutex::new(Tail::default()));
        let (done, is_done) = channel();
        let tail = Arc::clone(&kept);
        thread::spawn(move || {
            let mut part = [0; 8 * 1024];
            while let Ok(length) = reader.read(&mut part)
                && length > 0
            {
                let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
                tail.add(&part[..length]);
            }
            let _ = done.send(());
        });
        Self { kept, is_done }
    }

    fn end(&self) -> Tail {
        let _ = self.is_done.recv_timeout(TIME_TO_READ_THE_REST);
        std::mem::take(&mut *self.kept.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Tail {
    fn add(&mut self, part: &[u8]) {
        for piece in part.split_inclusive(|byte| *byte == b'\n') {
            let room = LONGEST_LINE_IN_BRACKETS.saturating_sub(self.line.len());
            self.line.extend_from_slice(&piece[..piece.len().min(room)]);
            if piece.ends_with(b"\n") {
                self.end_the_line();
            }
        }
        self.bytes.extend_from_slice(part);
        if self.bytes.len() > 2 * MOST_KEPT {
            self.cut();
        }
    }

    fn end_the_line(&mut self) {
        let line = without_control_codes(&String::from_utf8_lossy(&self.line));
        self.line.clear();
        if line.starts_with('[') {
            if self.in_brackets.len() == MOST_LINES_IN_BRACKETS {
                self.in_brackets.remove(0);
            }
            self.in_brackets.push(line);
        }
    }

    fn cut(&mut self) {
        let extra = self.bytes.len().saturating_sub(MOST_KEPT);
        self.bytes.drain(..extra);
        self.is_cut |= extra > 0;
    }

    fn readable(&self) -> String {
        let extra = self.bytes.len().saturating_sub(MOST_KEPT);
        let mut bytes = &self.bytes[extra..];
        if self.is_cut || extra > 0 {
            let line_end = bytes.iter().position(|byte| *byte == b'\n');
            bytes = line_end.map_or(b"", |end| &bytes[end + 1..]);
        }
        without_control_codes(&String::from_utf8_lossy(bytes))
    }
}

fn without_control_codes(text: &str) -> String {
    let mut readable = String::with_capacity(text.len());
    let mut line = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\n' => {
                readable.push_str(&line);
                readable.push('\n');
                line.clear();
            }
            '\r' if characters.peek() != Some(&'\n') => line.clear(),
            '\t' => line.push('\t'),
            '\u{8}' => {
                line.pop();
            }
            '\u{1b}' => skip_an_escape(&mut characters),
            '\u{9b}' => skip_a_sequence(&mut characters),
            _ if character.is_control() => {}
            _ => line.push(character),
        }
    }
    readable.push_str(&line);
    readable.trim_end().to_owned()
}

type Characters<'a> = std::iter::Peekable<std::str::Chars<'a>>;

fn skip_an_escape(characters: &mut Characters<'_>) {
    match characters.next() {
        Some('[') => skip_a_sequence(characters),
        Some(']' | 'P' | 'X' | '^' | '_') => {
            while let Some(character) = characters.next() {
                let is_end = character == '\u{7}' || character == '\u{9c}';
                if is_end || (character == '\u{1b}' && characters.next_if_eq(&'\\').is_some()) {
                    return;
                }
                if characters.peek() == Some(&'\n') {
                    return;
                }
            }
        }
        Some('(' | ')' | '*' | '+' | '#' | '%') => {
            characters.next();
        }
        Some(_) | None => {}
    }
}

fn skip_a_sequence(characters: &mut Characters<'_>) {
    while let Some(character) = characters.next_if(|character| *character != '\n') {
        if ('@'..='~').contains(&character) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_codes_and_drawn_over_lines_are_taken_out() {
        for (printed, readable) in [
            ("\u{1b}[1;31merror\u{1b}[0m: no\n", "error: no"),
            ("10%\r50%\r100%\ndone\r\n", "100%\ndone"),
            (
                "\u{1b}]8;;https://x.test\u{7}link\u{1b}]8;;\u{1b}\\ end",
                "link end",
            ),
            ("a\u{8}b\u{0}\u{7}\tc", "b\tc"),
            ("\u{1b}(Bplain\u{9b}2K", "plain"),
            ("ทดสอบ\n\n", "ทดสอบ"),
        ] {
            assert_eq!(without_control_codes(printed), readable, "{printed:?}");
        }
    }

    #[test]
    fn long_output_keeps_its_end_from_the_start_of_a_line() {
        let mut tail = Tail::default();
        for number in 0..60_000 {
            tail.add(format!("line {number}\n").as_bytes());
        }
        let text = tail.readable();
        assert!(text.len() <= MOST_KEPT);
        assert!(text.starts_with("line "), "{}", &text[..20]);
        assert!(text.ends_with("line 59999"));
        assert!(tail.bytes.len() <= 2 * MOST_KEPT);
    }
}
