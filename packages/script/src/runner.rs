use std::collections::VecDeque;
use std::mem;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pirap_application::ports::{
    ScriptFault, ScriptHost, ScriptLimits, ScriptOrder, ScriptOutcome, ScriptRunner,
    StopSwitch,
};
use pirap_domain::request::Request;

use crate::engine::{self, Call, Clock, Ending, Link, News, Record, error_at, locked};

const ENGINE_STACK: usize = 16 * 1024 * 1024;
const CALLS_IN_LINE: usize = 256;
const MOST_SENDS_AT_ONCE: usize = 16;
const BEAT: Duration = Duration::from_millis(10);
const TIME_TO_STOP: Duration = Duration::from_millis(50);
const TIME_TO_NOTICE_A_LIMIT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, Default)]
pub struct QuickJs;

impl ScriptRunner for QuickJs {
    fn run(&self, order: &ScriptOrder, host: &dyn ScriptHost, stop: &StopSwitch) -> ScriptOutcome {
        let (calls, incoming) = mpsc::sync_channel(CALLS_IN_LINE);
        let (news, engine_news) = mpsc::channel();
        let record = Arc::new(Mutex::new(Record::default()));
        let clock = Arc::new(Clock::new());
        let link = Link {
            calls: calls.clone(),
            news: engine_news,
            record: Arc::clone(&record),
            clock: Arc::clone(&clock),
            stop: stop.clone(),
            cookies: host.cookies(),
        };
        let engine = thread::Builder::new()
            .name("pirap-script".to_owned())
            .stack_size(ENGINE_STACK)
            .spawn({
                let order = order.clone();
                move || engine::run(order, link)
            });
        let desk = Desk {
            host,
            stop,
            clock: &clock,
            limits: order.limits,
            calls,
            news,
        };
        let ending = match engine {
            Ok(engine) => desk.serve(incoming, &engine),
            Err(error) => broken(&format!("did not start: {error}")),
        };
        let record = mem::take(&mut *locked(&record));
        ScriptOutcome {
            request: ending.request.unwrap_or_else(|| order.request.clone()),
            changes: record.changes,
            tests: record.tests.into_values().collect(),
            next: record.next,
            skips_request: record.skips_request,
            error: ending.error,
        }
    }
}

struct Desk<'a> {
    host: &'a dyn ScriptHost,
    stop: &'a StopSwitch,
    clock: &'a Clock,
    limits: ScriptLimits,
    calls: SyncSender<Call>,
    news: Sender<News>,
}

impl Desk<'_> {
    fn serve(&self, incoming: Receiver<Call>, engine: &JoinHandle<()>) -> Ending {
        let stop_sends = StopSwitch::default();
        thread::scope(|scope| {
            let mut line: VecDeque<(u32, Box<Request>)> = VecDeque::new();
            let mut sending = 0;
            let mut stopped_at = None;
            let ending = loop {
                if stopped_at.is_none() && self.stop.is_stopped() {
                    stopped_at = Some(Instant::now());
                    stop_sends.stop();
                    let _ = self.news.send(News::Stop);
                }
                if stopped_at.is_some_and(|at| at.elapsed() > TIME_TO_STOP) {
                    break ending_with(ScriptFault::Stopped);
                }
                if self.clock.ran() > self.limits.running + TIME_TO_NOTICE_A_LIMIT {
                    break ending_with(ScriptFault::RanTooLong(self.limits.running));
                }
                let is_gone = engine.is_finished();
                match incoming.recv_timeout(BEAT) {
                    Ok(Call::Print(line)) => self.host.print(line),
                    Ok(Call::Send(id, request)) => line.push_back((id, request)),
                    Ok(Call::Answered(id, result)) => {
                        sending -= 1;
                        let _ = self.news.send(News::Answered(id, result));
                    }
                    Ok(Call::Finished(ending)) => break *ending,
                    Err(_) if is_gone => break broken("broke down"),
                    Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
                }
                while sending < MOST_SENDS_AT_ONCE
                    && let Some((id, request)) = line.pop_front()
                {
                    let (host, stop, calls) = (self.host, &stop_sends, self.calls.clone());
                    let sender = thread::Builder::new().spawn_scoped(scope, move || {
                        let result = host.send(&request, stop).map(Arc::new);
                        let _ = calls.send(Call::Answered(id, result));
                    });
                    match sender {
                        Ok(_) => sending += 1,
                        Err(error) => {
                            let _ = self.news.send(News::Answered(id, Err(error.to_string())));
                        }
                    }
                }
            };
            stop_sends.stop();
            drop(incoming);
            ending
        })
    }
}

fn ending_with(fault: ScriptFault) -> Ending {
    Ending {
        request: None,
        error: Some(error_at(fault, None)),
    }
}

fn broken(how: &str) -> Ending {
    ending_with(ScriptFault::Thrown(format!(
        "Error: the script engine {how}"
    )))
}
