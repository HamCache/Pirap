use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::mem;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pirap_application::ports::{
    Answer, CookieJar, LineKind, LoadedPackages, NextRequest, PackageCall, PackageRefusal,
    ScriptError, ScriptFault, ScriptLimits, ScriptLine, ScriptMoment, ScriptOrder, ScriptValue,
    SecretHider, StopSwitch, TestResult, TestVerdict, ValueChange, VaultCall, VaultRefusal,
};
use pirap_domain::request::Request;
use pirap_domain::{Level, SecretValue};
use rquickjs::context::EvalOptions;
use rquickjs::{
    Context, Ctx, Error, Exception, Function, Object, Persistent, Runtime, Undefined, Value,
};

use crate::answers::{Answers, HeldAnswer, size_of_answer};
use crate::memory::{Budget, Metered};
use crate::packages::{Modules, Shelf};
use crate::place::{Place, SCRIPT};
use crate::visualizer::Drawn;
use crate::{library, native, request};

const DEEPEST_STACK: usize = 4 * 1024 * 1024;
const LEAST_MEMORY: usize = 256 * 1024;
const GARBAGE_BEFORE_COLLECTION: usize = 8 * 1024 * 1024;
const OPENING: &str = "(async function () {";
const CLOSING: &str = "\n})";
const LOOSE_BRACKET: &str = "a bracket closes more than the script opened";
const MOST_WAITING_SENDS: usize = 1_000;
const MOST_TESTS: usize = 10_000;
const MOST_LINES: usize = 10_000;
const MOST_PRINTED: usize = 16 * 1024 * 1024;
pub(crate) const LONGEST_TEXT: usize = 64 * 1024;
const BEAT_OF_A_QUESTION: Duration = Duration::from_millis(10);
const MORE: char = '…';
const FULL_MEMORY: [&str; 2] = ["out of memory", "string too long"];

pub(crate) type VaultReply = Result<Option<SecretValue>, VaultRefusal>;
pub(crate) type PackageReply = Result<LoadedPackages, PackageRefusal>;

pub(crate) enum Call {
    Print(ScriptLine),
    Send(u32, Box<Asked>),
    Vault(Box<VaultCall>, SyncSender<VaultReply>),
    Package(Box<PackageCall>, SyncSender<PackageReply>),
    Answered(u32, Box<Result<Answer, String>>),
    Finished(Box<Ending>),
}

pub(crate) struct Asked {
    pub(crate) request: Request,
    pub(crate) set_so_far: Vec<ValueChange>,
}

pub(crate) enum News {
    Answered(u32, Result<Arc<Answer>, String>),
    Stop,
}

#[derive(Default)]
pub(crate) struct Ending {
    pub(crate) request: Option<Request>,
    pub(crate) error: Option<ScriptError>,
}

#[derive(Default)]
pub(crate) struct Record {
    pub(crate) changes: Vec<ValueChange>,
    pub(crate) tests: BTreeMap<u32, TestResult>,
    pub(crate) next: Option<NextRequest>,
    pub(crate) skips_request: bool,
    pub(crate) drawn: Option<Drawn>,
}

pub(crate) struct Clock {
    start: Instant,
    ran: AtomicU64,
    running_since: AtomicU64,
}

const WAITING: u64 = u64::MAX;

impl Clock {
    pub(crate) fn new() -> Self {
        Self {
            start: Instant::now(),
            ran: AtomicU64::new(0),
            running_since: AtomicU64::new(0),
        }
    }

    fn now(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(WAITING - 1)
    }

    fn milliseconds(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1_000.0
    }

    pub(crate) fn ran(&self) -> Duration {
        let ran = self.ran.load(Ordering::Acquire);
        let current = match self.running_since.load(Ordering::Acquire) {
            WAITING => 0,
            since => self.now().saturating_sub(since),
        };
        Duration::from_nanos(ran.saturating_add(current))
    }

    fn pause(&self) {
        let since = self.running_since.swap(WAITING, Ordering::AcqRel);
        self.ran
            .fetch_add(self.now().saturating_sub(since), Ordering::AcqRel);
    }

    fn resume(&self) {
        self.running_since.store(self.now(), Ordering::Release);
    }
}

pub(crate) struct Link {
    pub(crate) calls: SyncSender<Call>,
    pub(crate) news: Receiver<News>,
    pub(crate) record: Arc<Mutex<Record>>,
    pub(crate) clock: Arc<Clock>,
    pub(crate) stop: StopSwitch,
    pub(crate) cookies: Option<Arc<dyn CookieJar>>,
    pub(crate) secrets: Arc<dyn SecretHider>,
    pub(crate) arrived: Arc<AtomicUsize>,
}

enum Silence {
    Stopped,
    NoAnswer,
}

pub(crate) struct State {
    limits: ScriptLimits,
    link: RefCell<Option<Link>>,
    clock: Arc<Clock>,
    stop: StopSwitch,
    budget: Rc<Budget>,
    end: RefCell<Option<ScriptError>>,
    is_ended_by_script: Cell<bool>,
    error: RefCell<Option<ScriptError>>,
    pub(crate) secrets: Arc<dyn SecretHider>,
    arrived: Arc<AtomicUsize>,
    is_compiling: Cell<bool>,
    answers: Answers,
    packages: Shelf,
    waiting_sends: RefCell<HashMap<u32, usize>>,
    places_of_changes: RefCell<HashMap<(Level, String), usize>>,
    collects_garbage_at: Cell<usize>,
    lines: Cell<usize>,
    printed: Cell<usize>,
}

pub(crate) fn error_at(fault: ScriptFault, place: Option<Place>) -> ScriptError {
    let first_shift = u32::try_from(OPENING.len()).unwrap_or_default();
    ScriptError {
        fault,
        line: place.map(|place| place.line),
        column: place.map(|place| match place.line {
            1 => place.column.saturating_sub(first_shift).max(1),
            _ => place.column,
        }),
    }
}

impl State {
    fn may_act(&self) -> bool {
        if self.is_compiling.get() {
            self.finish_with(ScriptFault::Syntax(LOOSE_BRACKET.to_owned()), None);
        }
        self.end.borrow().is_none()
    }

    fn call(&self, call: Call) {
        if !self.may_act() {
            return;
        }
        let calls = self.link.borrow().as_ref().map(|link| link.calls.clone());
        if calls.is_none_or(|calls| calls.send(call).is_err()) {
            self.finish_with(ScriptFault::Stopped, None);
        }
    }

    pub(crate) fn record(&self, write: impl FnOnce(&mut Record)) {
        if self.may_act()
            && let Some(link) = self.link.borrow().as_ref()
        {
            write(&mut locked(&link.record));
        }
    }

    pub(crate) fn cookies(&self) -> Option<Arc<dyn CookieJar>> {
        if !self.may_act() {
            return None;
        }
        self.link.borrow().as_ref()?.cookies.clone()
    }

    pub(crate) fn milliseconds(&self) -> f64 {
        self.clock.milliseconds()
    }

    pub(crate) fn shown(&self, text: String) -> String {
        let mut text = self.secrets.hide(text);
        if text.len() > LONGEST_TEXT {
            text.truncate(text.floor_char_boundary(LONGEST_TEXT));
            text.push(MORE);
        }
        text
    }

    pub(crate) fn print(&self, kind: LineKind, text: String, line: Option<u32>) {
        if self.lines.get() > MOST_LINES || self.printed.get() > MOST_PRINTED {
            return;
        }
        let text = self.shown(text);
        self.lines.set(self.lines.get() + 1);
        self.printed.set(self.printed.get() + text.len());
        if self.lines.get() <= MOST_LINES && self.printed.get() <= MOST_PRINTED {
            self.call(Call::Print(ScriptLine { kind, text, line }));
        } else {
            self.call(Call::Print(ScriptLine {
                kind: LineKind::Warn,
                text: format!(
                    "the script printed more than {MOST_LINES} lines or {MOST_PRINTED} bytes, the rest is left out"
                ),
                line,
            }));
        }
    }

    pub(crate) fn finish_with(&self, fault: ScriptFault, place: Option<Place>) {
        let fault = match fault {
            ScriptFault::Thrown(text) => ScriptFault::Thrown(self.shown(text)),
            ScriptFault::Syntax(text) => ScriptFault::Syntax(self.shown(text)),
            ScriptFault::NotSupported(name) => ScriptFault::NotSupported(self.shown(name)),
            other => other,
        };
        self.end
            .borrow_mut()
            .get_or_insert_with(|| error_at(fault, place));
    }

    pub(crate) fn fail(&self, reason: String, place: Option<Place>) {
        let reason = self.shown(reason);
        self.error
            .borrow_mut()
            .get_or_insert_with(|| error_at(ScriptFault::Thrown(reason), place));
    }

    fn hold(&self, ctx: &Ctx<'_>, bytes: usize) {
        let held = self.budget.held_outside().saturating_add(bytes);
        if held > self.collects_garbage_at.get() || !self.budget.has_room_for(bytes) {
            ctx.run_gc();
            let twice = self.budget.held_outside().saturating_mul(2);
            self.collects_garbage_at
                .set(twice.max(self.limits.memory / 4));
        }
        self.budget.hold(bytes);
        if !self.budget.has_room_for(0) {
            self.finish_with(ScriptFault::TooMuchMemory(self.limits.memory), None);
        }
    }

    pub(crate) fn change(
        &self,
        ctx: &Ctx<'_>,
        level: Level,
        name: String,
        value: Option<ScriptValue>,
    ) {
        let bytes_of = |value: &Option<ScriptValue>| {
            value
                .as_ref()
                .map_or(0, |value: &ScriptValue| value.text().len())
        };
        let key = (level, name);
        let known = self.places_of_changes.borrow().get(&key).copied();
        let mut old = None;
        self.hold(ctx, bytes_of(&value));
        match known {
            Some(place) => self.record(|record| {
                if let Some(change) = record.changes.get_mut(place) {
                    old = mem::replace(&mut change.value, value);
                }
            }),
            None => {
                let (level, name) = key.clone();
                self.hold(ctx, 2 * name.len() + size_of::<ValueChange>());
                self.record(|record| {
                    self.places_of_changes
                        .borrow_mut()
                        .insert(key, record.changes.len());
                    record.changes.push(ValueChange { level, name, value });
                });
            }
        }
        self.budget.release(bytes_of(&old));
    }

    pub(crate) fn test(&self, ctx: &Ctx<'_>, at: u32, name: String, verdict: TestVerdict) {
        let name = self.shown(name);
        let verdict = match verdict {
            TestVerdict::Failed { reason, line } => TestVerdict::Failed {
                reason: self.shown(reason),
                line,
            },
            other => other,
        };
        let bytes_of = |test: &TestResult| {
            let reason = match &test.verdict {
                TestVerdict::Failed { reason, .. } => reason.len(),
                TestVerdict::Passed | TestVerdict::Skipped => 0,
            };
            size_of::<TestResult>() + test.name.len() + reason
        };
        let test = TestResult { name, verdict };
        self.hold(ctx, bytes_of(&test));
        self.record(|record| {
            if let Some(old) = record.tests.insert(at, test) {
                self.budget.release(bytes_of(&old));
            }
            if record.tests.len() > MOST_TESTS {
                record.tests.remove(&at);
                self.finish_with(
                    ScriptFault::Thrown(format!(
                        "Error: a script can have at most {MOST_TESTS} tests"
                    )),
                    None,
                );
            }
        });
    }

    pub(crate) fn send(&self, ctx: &Ctx<'_>, id: u32, parts: &str) -> bool {
        if self.waiting_sends.borrow().len() >= MOST_WAITING_SENDS {
            return false;
        }
        match request::sent_by_script(parts) {
            Ok(request) => {
                let mut set_so_far = Vec::new();
                let mut bytes = parts.len();
                self.record(|record| {
                    bytes += record.changes.iter().map(bytes_of_change).sum::<usize>();
                });
                self.hold(ctx, bytes);
                self.record(|record| set_so_far.clone_from(&record.changes));
                self.waiting_sends.borrow_mut().insert(id, bytes);
                self.call(Call::Send(
                    id,
                    Box::new(Asked {
                        request,
                        set_so_far,
                    }),
                ));
            }
            Err(fault) => self.finish_with(fault, None),
        }
        true
    }

    pub(crate) fn use_the_vault(&self, call: VaultCall, place: Option<Place>) -> VaultReply {
        let (reply, answer) = mpsc::sync_channel(1);
        self.call(Call::Vault(Box::new(call), reply));
        if !self.may_act() {
            return Err(VaultRefusal::Stopped);
        }
        let answer = self.wait_for(&answer).unwrap_or_else(|silence| {
            Err(match silence {
                Silence::Stopped => VaultRefusal::Stopped,
                Silence::NoAnswer => VaultRefusal::Failed("the vault did not answer".to_owned()),
            })
        });
        match &answer {
            Err(VaultRefusal::NotAllowed) => self.finish_with(ScriptFault::VaultNotAllowed, place),
            Err(VaultRefusal::Stopped) => self.finish_with(ScriptFault::Stopped, place),
            Ok(_) | Err(VaultRefusal::Failed(_)) => {}
        }
        answer
    }

    fn wait_for<T>(&self, answer: &Receiver<T>) -> Result<T, Silence> {
        self.clock.pause();
        let answer = self.answer_in_time(answer);
        self.clock.resume();
        answer
    }

    fn answer_in_time<T>(&self, answer: &Receiver<T>) -> Result<T, Silence> {
        while !self.stop.is_stopped() {
            match answer.recv_timeout(BEAT_OF_A_QUESTION) {
                Ok(answer) if !self.stop.is_stopped() => return Ok(answer),
                Ok(_) => break,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Silence::NoAnswer),
            }
        }
        Err(Silence::Stopped)
    }

    pub(crate) fn use_a_package(
        &self,
        ctx: &Ctx<'_>,
        call: PackageCall,
        place: Option<Place>,
    ) -> Option<String> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.call(Call::Package(Box::new(call), reply));
        if !self.may_act() {
            return None;
        }
        let answer = self.wait_for(&answer).unwrap_or_else(|silence| {
            Err(match silence {
                Silence::Stopped => PackageRefusal::Stopped,
                Silence::NoAnswer => {
                    PackageRefusal::Failed("the package did not arrive".to_owned())
                }
            })
        });
        match answer {
            Ok(loaded) => {
                let wanted = loaded.wanted.to_string();
                let bytes = self.packages.add(loaded);
                self.hold(ctx, bytes);
                self.may_act().then_some(wanted)
            }
            Err(refusal) => {
                self.finish_with(refusal.into(), place);
                None
            }
        }
    }

    pub(crate) fn packages(&self) -> &Shelf {
        &self.packages
    }

    pub(crate) fn answers(&self) -> &Answers {
        &self.answers
    }

    pub(crate) fn release(&self, bytes: usize) {
        self.budget.release(bytes);
    }

    pub(crate) fn end_quietly(&self) {
        if self.may_act() {
            self.is_ended_by_script.set(true);
        }
    }

    fn arrived_news(&self) -> Option<News> {
        match self.link.borrow().as_ref()?.news.try_recv() {
            Ok(news) => Some(news),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(News::Stop),
        }
    }

    fn is_over(&self) -> bool {
        if self.end.borrow().is_some() || self.is_ended_by_script.get() {
            return true;
        }
        let limits = self.limits;
        let fault = if self.stop.is_stopped() {
            ScriptFault::Stopped
        } else if self.budget.is_exceeded() {
            ScriptFault::TooMuchMemory(limits.memory)
        } else if self.clock.ran() > limits.running {
            ScriptFault::RanTooLong(limits.running)
        } else {
            return false;
        };
        self.finish_with(fault, None);
        true
    }

    fn note_place(&self, place: Option<Place>) {
        if let Some(end) = self.end.borrow_mut().as_mut()
            && end.line.is_none()
        {
            *end = error_at(end.fault.clone(), place);
        }
    }

    fn is_waiting_too_long(&self, waited: Duration) -> bool {
        let limit = self.limits.waiting;
        let is_late = waited >= limit;
        if is_late {
            self.finish_with(ScriptFault::WaitedTooLong(limit), None);
        }
        is_late
    }

    fn drop_everything(&self) {
        self.link.take();
        self.answers.clear();
        self.packages.clear();
    }
}

fn bytes_of_change(change: &ValueChange) -> usize {
    let value = change.value.as_ref().map_or(0, |value| value.text().len());
    size_of::<ValueChange>() + change.name.len() + value
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn run(order: ScriptOrder, link: Link) {
    let calls = link.calls.clone();
    let ending = run_order(&order, link);
    let _ = calls.send(Call::Finished(Box::new(ending)));
}

fn run_order(order: &ScriptOrder, link: Link) -> Ending {
    let budget = Budget::new(order.limits.memory.max(LEAST_MEMORY));
    let state = Rc::new(State {
        clock: Arc::clone(&link.clock),
        stop: link.stop.clone(),
        secrets: Arc::clone(&link.secrets),
        arrived: Arc::clone(&link.arrived),
        link: RefCell::new(Some(link)),
        budget: Rc::clone(&budget),
        end: RefCell::new(None),
        is_ended_by_script: Cell::new(false),
        error: RefCell::new(None),
        is_compiling: Cell::new(false),
        answers: Answers::default(),
        packages: Shelf::default(),
        waiting_sends: RefCell::default(),
        places_of_changes: RefCell::default(),
        collects_garbage_at: Cell::new(order.limits.memory / 4),
        lines: Cell::new(0),
        printed: Cell::new(0),
        limits: order.limits,
    });
    let unusable = |error: Error| {
        let fault = if budget.is_exceeded() || matches!(error, Error::Allocation) {
            ScriptFault::TooMuchMemory(state.limits.memory)
        } else {
            ScriptFault::Thrown(format!("Error: the script engine did not start: {error}"))
        };
        Ending {
            request: None,
            error: Some(error_at(fault, None)),
        }
    };
    let runtime = match Runtime::new_with_alloc(Metered(Rc::clone(&budget))) {
        Ok(runtime) => runtime,
        Err(error) => return unusable(error),
    };
    runtime.set_max_stack_size(DEEPEST_STACK);
    runtime.set_gc_threshold(GARBAGE_BEFORE_COLLECTION.min(state.limits.memory / 4));
    let watched = Rc::clone(&state);
    runtime.set_interrupt_handler(Some(Box::new(move || watched.is_over())));
    runtime.set_loader(Modules(Rc::clone(&state)), Modules(Rc::clone(&state)));
    let rejections = Rejections::default();
    rejections.follow(&runtime);
    let context = match Context::full(&runtime) {
        Ok(context) => context,
        Err(error) => {
            mem::forget(runtime);
            // SAFETY: the runtime is forgotten, so nothing reaches its memory any more.
            unsafe { budget.release_everything() };
            return unusable(error);
        }
    };
    let parts = context.with(|ctx| {
        let parts = run_script(&ctx, order, &state, &rejections);
        rejections.clear();
        parts.unwrap_or_else(|error| {
            note(&ctx, &state, &error);
            None
        })
    });
    let end = state.end.take();
    state.drop_everything();
    if end.is_some() || state.is_ended_by_script.get() || budget.is_exceeded() {
        mem::forget(context);
        mem::forget(runtime);
        // SAFETY: the context and the runtime are forgotten, and every value of the script was
        // dropped with the closure above, so nothing reaches this memory any more.
        unsafe { budget.release_everything() };
    }
    let first_error = end.or_else(|| state.error.take());
    let is_changeable = order.moment == ScriptMoment::BeforeRequest;
    match parts
        .filter(|_| is_changeable)
        .map(|parts| request::changed(&order.request, &parts))
    {
        None => Ending {
            request: None,
            error: first_error,
        },
        Some(Ok(request)) => Ending {
            request: Some(request),
            error: first_error,
        },
        Some(Err(fault)) => Ending {
            request: None,
            error: first_error.or_else(|| Some(error_at(fault, None))),
        },
    }
}

struct Desk<'js> {
    settle: Function<'js>,
    run_timer: Function<'js>,
    until_timer: Function<'js>,
}

fn run_script<'js>(
    ctx: &Ctx<'js>,
    order: &ScriptOrder,
    state: &Rc<State>,
    rejections: &Rejections,
) -> rquickjs::Result<Option<String>> {
    let install: Function<'js> = library::PM.load(ctx)?.get()?;
    let facts = ctx.json_parse(request::facts(order))?;
    let answer = order
        .answer
        .as_ref()
        .map(|answer| HeldAnswer::instance(ctx, state, Arc::clone(answer), 0))
        .transpose()?;
    let api: Object<'js> = install.call((native::functions(ctx, state)?, facts, answer))?;
    let desk = Desk {
        settle: api.get("settle")?,
        run_timer: api.get("runTimer")?,
        until_timer: api.get("untilTimer")?,
    };
    let is_whole: Function<'js> = api.get("isWhole")?;
    let start: Function<'js> = api.get("start")?;
    let Some(main) = compile(ctx, &order.source, state, &is_whole) else {
        return Ok(None);
    };
    start.call::<_, ()>((main,))?;
    wait_for_everything(ctx, state, &desk)?;
    if state.is_over() {
        return Ok(None);
    }
    if let Some(reason) = rejections.first(ctx) {
        api.get::<_, Function<'js>>("fail")?
            .call::<_, ()>((reason,))?;
    }
    let parts: String = api.get::<_, Function<'js>>("finish")?.call(())?;
    Ok((!state.is_over()).then_some(parts))
}

fn compile<'js>(
    ctx: &Ctx<'js>,
    source: &str,
    state: &State,
    is_whole: &Function<'js>,
) -> Option<Value<'js>> {
    let mut options = EvalOptions::default();
    options.strict = false;
    options.filename = Some(SCRIPT.to_owned());
    let whole = format!("{OPENING}{source}{CLOSING}");
    let inside = whole[1..whole.len() - 1].to_owned();
    state.is_compiling.set(true);
    let main: rquickjs::Result<Value<'js>> = ctx.eval_with_options(whole, options);
    let is_whole = main
        .as_ref()
        .is_ok_and(|main| is_whole.call((main.clone(), inside)).unwrap_or(false));
    let main = main.map(|main| (is_whole && !state.is_over()).then_some(main));
    state.is_compiling.set(false);
    match main {
        Ok(Some(main)) => Some(main),
        Ok(None) => {
            if !state.is_over() {
                state.finish_with(ScriptFault::Syntax(LOOSE_BRACKET.to_owned()), None);
            }
            None
        }
        Err(error) => {
            let (reason, place) = caught(ctx, &error);
            let last = u32::try_from(source.lines().count().max(1)).unwrap_or(u32::MAX);
            let place = place.map(|place| Place {
                line: place.line.min(last),
                ..place
            });
            let fault = if state.is_over() {
                None
            } else if place.is_some() {
                Some(ScriptFault::Syntax(reason))
            } else {
                Some(ScriptFault::Thrown(reason))
            };
            if let Some(fault) = fault {
                state.finish_with(fault, place);
            }
            None
        }
    }
}

fn wait_for_everything<'js>(
    ctx: &Ctx<'js>,
    state: &Rc<State>,
    desk: &Desk<'js>,
) -> rquickjs::Result<()> {
    let mut waited = Duration::ZERO;
    loop {
        while let Err(error) = ctx.drain_jobs() {
            let reason = error.into_value(ctx)?;
            if state.is_over() {
                state.note_place(place_of(&reason));
                return Ok(());
            }
            note_internal(state, &reason);
        }
        if state.is_over() {
            return Ok(());
        }
        let has_run_a_timer: bool = desk.run_timer.call(())?;
        let news = state.arrived_news();
        if has_run_a_timer || news.is_some() {
            if let Some(news) = news {
                take(ctx, state, desk, news)?;
            }
            continue;
        }
        let until_timer: f64 = desk.until_timer.call(())?;
        let until_timer = (until_timer >= 0.0)
            .then(|| Duration::try_from_secs_f64(until_timer / 1_000.0).unwrap_or(Duration::MAX));
        if state.waiting_sends.borrow().is_empty() && until_timer.is_none() {
            return Ok(());
        }
        if state.is_waiting_too_long(waited) {
            return Ok(());
        }
        let left = state.limits.waiting - waited;
        let began = Instant::now();
        state.clock.pause();
        let news = state.link.borrow().as_ref().map(|link| {
            link.news
                .recv_timeout(until_timer.unwrap_or(left).min(left))
        });
        state.clock.resume();
        waited += began.elapsed();
        match news {
            Some(Ok(news)) => take(ctx, state, desk, news)?,
            Some(Err(RecvTimeoutError::Timeout)) => {}
            Some(Err(RecvTimeoutError::Disconnected)) | None => {
                state.finish_with(ScriptFault::Stopped, None);
            }
        }
    }
}

fn take<'js>(
    ctx: &Ctx<'js>,
    state: &Rc<State>,
    desk: &Desk<'js>,
    news: News,
) -> rquickjs::Result<()> {
    match news {
        News::Answered(id, result) => settle(ctx, state, desk, id, result),
        News::Stop => {
            state.finish_with(ScriptFault::Stopped, None);
            Ok(())
        }
    }
}

fn settle<'js>(
    ctx: &Ctx<'js>,
    state: &Rc<State>,
    desk: &Desk<'js>,
    id: u32,
    result: Result<Arc<Answer>, String>,
) -> rquickjs::Result<()> {
    let request = state.waiting_sends.borrow_mut().remove(&id);
    state.release(request.unwrap_or_default());
    match result {
        Ok(answer) => {
            let bytes = size_of_answer(&answer);
            state.arrived.fetch_sub(bytes, Ordering::AcqRel);
            state.hold(ctx, bytes);
            let facts = request::answer_facts(&answer).to_string();
            let answer = HeldAnswer::instance(ctx, state, answer, bytes)?;
            desk.settle.call((id, Undefined, facts, answer))
        }
        Err(problem) => desk.settle.call((id, problem)),
    }
}

fn note(ctx: &Ctx<'_>, state: &State, error: &Error) {
    let thrown = matches!(error, Error::Exception).then(|| ctx.catch());
    if state.is_over() {
        state.note_place(thrown.as_ref().and_then(place_of));
        return;
    }
    match thrown {
        Some(reason) => note_internal(state, &reason),
        None => state.finish_with(ScriptFault::Thrown(format!("Error: {error}")), None),
    }
}

fn note_internal(state: &State, reason: &Value<'_>) {
    let text = describe(reason);
    let place = place_of(reason);
    if FULL_MEMORY.iter().any(|full| text.ends_with(full)) {
        state.finish_with(ScriptFault::TooMuchMemory(state.limits.memory), place);
    } else {
        state.finish_with(ScriptFault::Thrown(text), place);
    }
}

fn caught(ctx: &Ctx<'_>, error: &Error) -> (String, Option<Place>) {
    if !matches!(error, Error::Exception) {
        return (format!("Error: {error}"), None);
    }
    let reason = ctx.catch();
    (describe(&reason), place_of(&reason))
}

fn exception<'js>(reason: &Value<'js>) -> Option<Exception<'js>> {
    Exception::from_object(reason.as_object()?.clone())
}

fn describe(reason: &Value<'_>) -> String {
    let name = reason
        .as_object()
        .and_then(|error| error.get::<_, String>("name").ok())
        .unwrap_or_else(|| "Error".to_owned());
    let message = exception(reason).and_then(|error| error.message());
    let message = message.unwrap_or_else(|| "something that is not an error was thrown".to_owned());
    if name == "SyntaxError" {
        message
    } else {
        format!("{name}: {message}")
    }
}

fn place_of(reason: &Value<'_>) -> Option<Place> {
    let opening = OPENING.len();
    Place::in_stack(&exception(reason)?.stack()?)
        .filter(|place| place.line > 1 || place.column as usize > opening)
}

#[derive(Clone, Default)]
struct Rejections(Rc<RefCell<Vec<Rejection>>>);

struct Rejection {
    promise: Persistent<Value<'static>>,
    reason: Persistent<Value<'static>>,
}

impl Rejections {
    fn follow(&self, runtime: &Runtime) {
        let list = Rc::clone(&self.0);
        runtime.set_host_promise_rejection_tracker(Some(Box::new(
            move |ctx, promise, reason, is_handled| {
                if is_handled {
                    list.borrow_mut().retain(|rejection| {
                        rejection
                            .promise
                            .clone()
                            .restore(&ctx)
                            .is_ok_and(|held| held != promise)
                    });
                } else {
                    list.borrow_mut().push(Rejection {
                        promise: Persistent::save(&ctx, promise),
                        reason: Persistent::save(&ctx, reason),
                    });
                }
            },
        )));
    }

    fn first<'js>(&self, ctx: &Ctx<'js>) -> Option<Value<'js>> {
        let list = self.0.borrow();
        list.first()?.reason.clone().restore(ctx).ok()
    }

    fn clear(&self) {
        self.0.take();
    }
}
