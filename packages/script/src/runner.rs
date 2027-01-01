use std::collections::VecDeque;
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pirap_application::ports::{
    Answer, PackageCall, PackageRefusal, ScriptFault, ScriptHost, ScriptLimits, ScriptOrder,
    ScriptOutcome, ScriptRunner, StopSwitch, VaultCall, VaultRefusal,
};

use crate::answers::size_of_answer;
use crate::engine::{
    self, Asked, Call, Clock, Ending, Link, News, PackageReply, Record, VaultReply, error_at,
    locked,
};

const ENGINE_STACK: usize = 16 * 1024 * 1024;
const CALLS_IN_LINE: usize = 256;
const MOST_SENDS_AT_ONCE: usize = 16;
const BEAT: Duration = Duration::from_millis(10);
const TIME_TO_STOP: Duration = Duration::from_millis(50);
const TIME_TO_NOTICE_A_LIMIT: Duration = Duration::from_millis(250);
const MOST_LEFT_BEHIND: usize = 4;

static LEFT_BEHIND: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, Default)]
pub struct QuickJs;

impl ScriptRunner for QuickJs {
    fn run(&self, order: &ScriptOrder, host: &dyn ScriptHost, stop: &StopSwitch) -> ScriptOutcome {
        let left_behind = LEFT_BEHIND.load(Ordering::Acquire);
        if left_behind >= MOST_LEFT_BEHIND {
            return outcome(
                order,
                Record::default(),
                broken(&format!(
                    "still runs {left_behind} earlier scripts that do not end"
                )),
            );
        }
        let (calls, incoming) = mpsc::sync_channel(CALLS_IN_LINE);
        let (news, engine_news) = mpsc::channel();
        let record = Arc::new(Mutex::new(Record::default()));
        let clock = Arc::new(Clock::new());
        let arrived = Arc::new(AtomicUsize::new(0));
        let link = Link {
            calls: calls.clone(),
            news: engine_news,
            record: Arc::clone(&record),
            clock: Arc::clone(&clock),
            stop: stop.clone(),
            cookies: host.cookies(),
            secrets: host.secrets(),
            arrived: Arc::clone(&arrived),
        };
        let watch = Arc::new(Watch::default());
        let engine = thread::Builder::new()
            .name("pirap-script".to_owned())
            .stack_size(ENGINE_STACK)
            .spawn({
                let order = order.clone();
                let on_its_way = OnItsWay(Arc::clone(&watch));
                move || {
                    engine::run(order, link);
                    drop(on_its_way);
                }
            });
        let desk = Desk {
            host,
            stop,
            clock: &clock,
            limits: order.limits,
            calls,
            news,
            arrived: &arrived,
            watch: &watch,
        };
        let ending = match engine {
            Ok(engine) => desk.serve(incoming, &engine),
            Err(error) => broken(&format!("did not start: {error}")),
        };
        let record = mem::take(&mut *locked(&record));
        outcome(order, record, ending)
    }
}

fn outcome(order: &ScriptOrder, record: Record, ending: Ending) -> ScriptOutcome {
    ScriptOutcome {
        request: ending.request.unwrap_or_else(|| order.request.clone()),
        changes: record.changes,
        tests: record.tests.into_values().collect(),
        next: record.next,
        skips_request: record.skips_request,
        error: ending.error,
        visual: record.drawn.map(|drawn| drawn.found_in(&order.source)),
    }
}

#[derive(Default)]
struct Watch {
    is_one_side_gone: AtomicBool,
}

impl Watch {
    fn is_the_other_side_gone(&self) -> bool {
        self.is_one_side_gone.swap(true, Ordering::AcqRel)
    }

    fn leave_behind(&self) {
        LEFT_BEHIND.fetch_add(1, Ordering::AcqRel);
        if self.is_the_other_side_gone() {
            LEFT_BEHIND.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

struct OnItsWay(Arc<Watch>);

impl Drop for OnItsWay {
    fn drop(&mut self) {
        if self.0.is_the_other_side_gone() {
            LEFT_BEHIND.fetch_sub(1, Ordering::AcqRel);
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
    arrived: &'a AtomicUsize,
    watch: &'a Watch,
}

impl Desk<'_> {
    fn serve(&self, incoming: Receiver<Call>, engine: &JoinHandle<()>) -> Ending {
        let stop_sends = StopSwitch::default();
        thread::scope(|scope| {
            let mut line: VecDeque<(u32, Box<Asked>)> = VecDeque::new();
            let mut sending = 0;
            let mut stopped_at = None;
            let ending = loop {
                if stopped_at.is_none() && self.stop.is_stopped() {
                    stopped_at = Some(Instant::now());
                    stop_sends.stop();
                    let _ = self.news.send(News::Stop);
                }
                if stopped_at.is_some_and(|at| at.elapsed() > TIME_TO_STOP) {
                    self.watch.leave_behind();
                    break ending_with(ScriptFault::Stopped);
                }
                if self.clock.ran() > self.limits.running + TIME_TO_NOTICE_A_LIMIT {
                    self.watch.leave_behind();
                    break ending_with(ScriptFault::RanTooLong(self.limits.running));
                }
                let is_gone = engine.is_finished();
                match incoming.recv_timeout(BEAT) {
                    Ok(Call::Print(line)) => self.host.print(line),
                    Ok(Call::Send(id, asked)) => line.push_back((id, asked)),
                    Ok(Call::Vault(call, reply)) => {
                        let (host, stop) = (self.host, &stop_sends);
                        let _ = thread::Builder::new().spawn_scoped(scope, move || {
                            let _ = reply.send(use_the_vault(host, &call, stop));
                        });
                    }
                    Ok(Call::Package(call, reply)) => {
                        let (host, stop) = (self.host, &stop_sends);
                        let _ = thread::Builder::new().spawn_scoped(scope, move || {
                            let _ = reply.send(use_a_package(host, &call, stop));
                        });
                    }
                    Ok(Call::Answered(id, result)) => {
                        sending -= 1;
                        let result = (*result).map(|answer| self.arrive(answer));
                        let _ = self.news.send(News::Answered(id, result));
                    }
                    Ok(Call::Finished(ending)) => break *ending,
                    Err(_) if is_gone => break broken("broke down"),
                    Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
                }
                while self.has_room_to_send(sending)
                    && let Some((id, asked)) = line.pop_front()
                {
                    let (host, stop, calls) = (self.host, &stop_sends, self.calls.clone());
                    let sender = thread::Builder::new().spawn_scoped(scope, move || {
                        let result = panic::catch_unwind(AssertUnwindSafe(|| {
                            host.send(&asked.request, &asked.set_so_far, stop)
                        }))
                        .unwrap_or_else(|_| Err("the request broke down".to_owned()));
                        let _ = calls.send(Call::Answered(id, Box::new(result)));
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

impl Desk<'_> {
    fn has_room_to_send(&self, sending: usize) -> bool {
        let arrived = self.arrived.load(Ordering::Acquire);
        let on_the_way = sending.saturating_add(1).saturating_mul(self.limits.answer);
        let is_first = sending == 0 && arrived == 0;
        sending < MOST_SENDS_AT_ONCE
            && (is_first || arrived.saturating_add(on_the_way) <= self.limits.memory)
    }

    fn arrive(&self, mut answer: Answer) -> Arc<Answer> {
        if answer.body.len() > self.limits.answer {
            answer.body.truncate(self.limits.answer);
            answer.body.shrink_to_fit();
            answer.is_body_cut = true;
        }
        self.arrived
            .fetch_add(size_of_answer(&answer), Ordering::AcqRel);
        Arc::new(answer)
    }
}

fn use_the_vault(host: &dyn ScriptHost, call: &VaultCall, stop: &StopSwitch) -> VaultReply {
    panic::catch_unwind(AssertUnwindSafe(|| host.use_the_vault(call, stop)))
        .unwrap_or_else(|_| Err(VaultRefusal::Failed("the vault broke down".to_owned())))
}

fn use_a_package(host: &dyn ScriptHost, call: &PackageCall, stop: &StopSwitch) -> PackageReply {
    panic::catch_unwind(AssertUnwindSafe(|| host.package(call, stop))).unwrap_or_else(|_| {
        let why = "the download of the package broke down".to_owned();
        Err(PackageRefusal::Failed(why))
    })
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

#[cfg(test)]
mod tests {
    use pirap_application::ports::{
        CookieJar, ScriptInfo, ScriptLine, ScriptMoment, SecretHider, ValueChange,
    };
    use pirap_domain::request::Request;

    use super::*;

    const TIME_ON_A_SLOW_COMPUTER: Duration = Duration::from_secs(30);

    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    struct Quiet;

    impl SecretHider for Quiet {
        fn hide(&self, text: String) -> String {
            text
        }
    }

    impl ScriptHost for Quiet {
        fn send(&self, _: &Request, _: &[ValueChange], _: &StopSwitch) -> Result<Answer, String> {
            Err("nothing answers here".to_owned())
        }

        fn cookies(&self) -> Option<Arc<dyn CookieJar>> {
            None
        }

        fn secrets(&self) -> Arc<dyn SecretHider> {
            Arc::new(Self)
        }

        fn use_the_vault(&self, _: &VaultCall, _: &StopSwitch) -> VaultReply {
            Err(VaultRefusal::NotAllowed)
        }

        fn print(&self, _: ScriptLine) {}
    }

    fn run(source: &str) -> Option<ScriptFault> {
        let order = ScriptOrder {
            name: String::new(),
            source: source.to_owned(),
            moment: ScriptMoment::BeforeRequest,
            request: Request::default(),
            answer: None,
            levels_nearest_first: Vec::new(),
            info: ScriptInfo::default(),
            limits: ScriptLimits {
                running: TIME_ON_A_SLOW_COMPUTER,
                ..ScriptLimits::default()
            },
        };
        let outcome = QuickJs.run(&order, &Quiet, &StopSwitch::default());
        outcome.error.map(|error| error.fault)
    }

    #[test]
    fn a_new_script_is_refused_while_too_many_old_ones_never_end() {
        let _turn = locked(&ONE_AT_A_TIME);
        let watches: Vec<Arc<Watch>> = (0..MOST_LEFT_BEHIND).map(|_| Arc::default()).collect();
        for watch in &watches {
            assert_eq!(run("1;"), None);
            watch.leave_behind();
        }
        let refusal = "Error: the script engine still runs 4 earlier scripts that do not end";
        assert_eq!(run("1;"), Some(ScriptFault::Thrown(refusal.to_owned())));
        for watch in watches {
            drop(OnItsWay(watch));
        }
        assert_eq!(run("1;"), None);
    }

    #[test]
    fn a_thread_that_ended_first_is_not_counted_as_left_behind() {
        let _turn = locked(&ONE_AT_A_TIME);
        let watch = Arc::new(Watch::default());
        drop(OnItsWay(Arc::clone(&watch)));
        watch.leave_behind();
        assert_eq!(LEFT_BEHIND.load(Ordering::Acquire), 0);
    }
}
