use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pirap_domain::request::Request;
use pirap_domain::{
    Address, BranchKey, Carried, DocKind, DocPath, Document, Globals, Level as LevelName,
    LevelValues, LocalValue, Reach, RedactedText, Redactor, ResolvedValue, RunValue, SecretMap,
    SecretSlot, SecretValue, ServerOrigin, VarName, spellings_in_the_host,
};

use super::consent::Gate;
use super::cookies::{WorkspaceCookies, add_cookies};
use super::dev_log::{AskedBy, RequestOrigin, Traced};
use super::group_settings::OnlyRows;
use super::saving::{Job, Stopped};
use super::secret_sources::secret_parts_of;
use super::{Notice, OpenDraft, State, WorkspaceSession};
use crate::lock;
use crate::ports::{
    Answer, ConsoleLine, CookieJar, FinishedTest, KeptIn, LineKind, LoadedPackages, LocalChanges,
    PackageCall, PackageRefusal, ScriptError, ScriptEvent, ScriptFault, ScriptHost, ScriptInfo,
    ScriptLevel, ScriptLimits, ScriptLine, ScriptMoment, ScriptOrder, ScriptPlace, ScriptValue,
    SecretChanges, SecretHider, SendError, SendSettings, StopSwitch, TestResult, TestVerdict,
    ValueChange, VaultCall, VaultRefusal, WrittenValue,
};
use crate::privacy::Privacy;
use crate::save_guard::Answers;
use crate::sending::{
    Around, Level, OnScreen, Prepared, ScriptProblem, ScriptReport, SendPorts, SendProblem,
    StoppedByScript, ValuesOfScripts, WhyStopped, deliveries_to, prepare, stays_with_its_server,
};
use crate::variables::names_set_secretly_by_scripts;

const MOST_BYTES_OF_A_TEXT: usize = 10 * 1024;
const MOST_LINES: usize = 1000;
const MOST_BYTES_OF_ANSWERS: usize = 64 * 1024 * 1024;

pub(super) struct Scripting<'a> {
    pub session: &'a WorkspaceSession,
    pub ports: &'a SendPorts,
    pub gate: &'a Gate<'a>,
    pub path: &'a DocPath,
    pub stop: &'a StopSwitch,
    pub jar: Arc<WorkspaceCookies>,
    pub on_screen: OnScreen,
    set_for_this_run: BTreeMap<VarName, ScriptValue>,
    removed_labels: BTreeSet<(DocPath, VarName)>,
    secrets: Mutex<Vec<SecretValue>>,
    pub(super) hider: Arc<SecretsOfTheSend>,
    reached: Arc<Reached>,
    bytes_of_answers: AtomicUsize,
    pub(super) report: Mutex<ScriptReport>,
}

#[derive(Debug)]
pub(super) struct Reached {
    document: DocPath,
    a_secret: AtomicBool,
    an_unknown_value: AtomicBool,
    answers_of: Mutex<BTreeSet<ServerOrigin>>,
    cookies_of: Mutex<BTreeSet<ServerOrigin>>,
}

impl Reached {
    fn new(document: DocPath) -> Self {
        Self {
            document,
            a_secret: AtomicBool::new(false),
            an_unknown_value: AtomicBool::new(false),
            answers_of: Mutex::default(),
            cookies_of: Mutex::default(),
        }
    }

    fn a_secret(&self) {
        self.a_secret.store(true, Ordering::Relaxed);
    }

    fn an_unknown_value(&self) {
        self.an_unknown_value.store(true, Ordering::Relaxed);
    }

    fn of_a_value(&self) -> Reach {
        let answers_of = lock(&self.answers_of);
        let has_an_older_value = self.an_unknown_value.load(Ordering::Relaxed);
        let has_a_secret = self.a_secret.load(Ordering::Relaxed);
        if has_a_secret || !lock(&self.cookies_of).is_empty() {
            Reach::Private
        } else if answers_of.is_empty() {
            if has_an_older_value {
                Reach::Unknown
            } else {
                Reach::NothingPrivate
            }
        } else if has_an_older_value {
            Reach::Private
        } else {
            Reach::From(answers_of.clone())
        }
    }

    fn of_a_value_on_screen(&self) -> Reach {
        match self.of_a_value() {
            Reach::Private | Reach::Unknown => Reach::Unknown,
            reach @ (Reach::From(_) | Reach::NothingPrivate) => reach,
        }
    }

    fn an_answer(&self, asked_at: &str, answer: &Answer) {
        let hops = answer.hops.iter().map(|hop| &hop.sent);
        let steps = hops.chain([&answer.sent]).map(|sent| sent.url.as_str());
        let after_the_first = steps.skip(1);
        for url in std::iter::once(asked_at).chain(after_the_first) {
            self.a_word_of(url);
        }
    }

    fn a_word_of(&self, url: &str) {
        match url.parse() {
            Ok(from) => {
                lock(&self.answers_of).insert(from);
            }
            Err(_) => self.a_secret(),
        }
    }

    fn is_anything_private(&self) -> bool {
        self.a_secret.load(Ordering::Relaxed)
            || !lock(&self.answers_of).is_empty()
            || !lock(&self.cookies_of).is_empty()
    }

    pub fn carried_to(&self, to: &Address, settings: &SendSettings) -> Option<Carried> {
        let to = ServerOrigin::of(to);
        let stays = stays_with_its_server(settings);
        let has_foreign_cookies = lock(&self.cookies_of)
            .iter()
            .any(|from| *from != to || !stays);
        let has_foreign_answers = lock(&self.answers_of).iter().any(|from| *from != to);
        let is_asked =
            self.a_secret.load(Ordering::Relaxed) || has_foreign_cookies || has_foreign_answers;
        is_asked.then(|| self.carried())
    }

    fn is_private_for(&self, to: &Address) -> bool {
        let to = ServerOrigin::of(to);
        let is_foreign = |origins: &Mutex<BTreeSet<ServerOrigin>>| {
            let origins = lock(origins);
            origins.iter().any(|from| *from != to)
        };
        self.a_secret.load(Ordering::Relaxed)
            || is_foreign(&self.cookies_of)
            || is_foreign(&self.answers_of)
    }

    fn carried(&self) -> Carried {
        Carried::Script {
            document: self.document.clone(),
        }
    }
}

#[derive(Debug)]
struct ScriptJar {
    inner: Arc<WorkspaceCookies>,
    reached: Arc<Reached>,
}

impl CookieJar for ScriptJar {
    fn header_for(&self, url: &str) -> Option<SecretValue> {
        let cookies = self.inner.header_for(url)?;
        let from = Address::of(url).ok()?;
        let private = self.inner.scripts_with_something_private_for(&from);
        if !private.is_empty() {
            self.reached.a_secret();
        }
        lock(&self.reached.cookies_of).insert(ServerOrigin::of(&from));
        Some(cookies)
    }

    fn take(&self, url: &str, set_cookie: &[String]) {
        let to = Address::of(url);
        let is_private = to.is_ok_and(|to| self.reached.is_private_for(&to));
        let private_to = is_private.then_some(&self.reached.document);
        self.inner.take_all(url, set_cookie, private_to);
    }
}

struct Script {
    place: ScriptPlace,
    source: String,
}

struct Host<'a> {
    scripting: &'a Scripting<'a>,
    place: &'a ScriptPlace,
    jar: Arc<ScriptJar>,
}

impl ScriptHost for Host<'_> {
    fn send(
        &self,
        request: &Request,
        set_so_far: &[ValueChange],
        stop: &StopSwitch,
    ) -> Result<Answer, String> {
        let scripting = self.scripting;
        let answer = scripting.send_for_a_script(request, set_so_far, stop);
        answer.map_err(|problem| scripting.hidden(&problem.to_string()).to_string())
    }

    fn cookies(&self) -> Option<Arc<dyn CookieJar>> {
        Some(self.jar.clone())
    }

    fn secrets(&self) -> Arc<dyn SecretHider> {
        self.scripting.hider.clone()
    }

    fn use_the_vault(
        &self,
        call: &VaultCall,
        stop: &StopSwitch,
    ) -> Result<Option<SecretValue>, VaultRefusal> {
        let scripting = self.scripting;
        let used = scripting.use_the_vault(self.place, call, stop);
        used.map_err(|refusal| match refusal {
            VaultRefusal::Failed(why) => VaultRefusal::Failed(scripting.hidden(&why).to_string()),
            refusal @ (VaultRefusal::NotAllowed | VaultRefusal::Stopped) => refusal,
        })
    }

    fn package(
        &self,
        call: &PackageCall,
        stop: &StopSwitch,
    ) -> Result<LoadedPackages, PackageRefusal> {
        let scripting = self.scripting;
        let loaded = scripting.package(self.place, call, stop);
        loaded.map_err(|refusal| scripting.hidden_refusal(refusal))
    }

    fn print(&self, line: ScriptLine) {
        self.scripting.print(self.place, line);
    }
}

struct SecretsKnownNow {
    used: Redactor,
    privacy: Privacy,
}

pub(super) struct SecretsOfTheSend(Mutex<SecretsKnownNow>);

impl SecretHider for SecretsOfTheSend {
    fn hide(&self, text: String) -> String {
        let known = lock(&self.0);
        let text = known.used.redact(&text);
        known.privacy.hide_in_a_page(text.as_str()).to_string()
    }
}

impl ValuesOfScripts for WorkspaceSession {
    fn may_hide_a_secret(&self, collection: &DocPath, home: &DocPath) -> bool {
        let is_of_the_collection = |path: &DocPath| collection.holds(path) || path == collection;
        let is_shared = !is_of_the_collection(home);
        let with_the_vault = self.collections_with_the_vault();
        if with_the_vault.map_or(true, |allowed| {
            allowed.contains(collection) || (is_shared && !allowed.is_empty())
        }) {
            return true;
        }
        let could_be_read = |path: &DocPath| match path.kind() {
            DocKind::Environment => home.kind() != DocKind::Environment,
            DocKind::Collection | DocKind::Folder => is_shared || is_of_the_collection(path),
            _ => false,
        };
        let state = self.state();
        let open = state.documents.keys().chain(state.drafts.keys());
        let mut readable = open.filter(|path| could_be_read(path));
        readable.any(|path| {
            let sheet = state.sheet(path);
            sheet.is_some_and(|sheet| Level::of(path, sheet).has_a_secret())
        })
    }

    fn reached_something_private(&self) -> bool {
        false
    }
}

impl ValuesOfScripts for Scripting<'_> {
    fn may_hide_a_secret(&self, collection: &DocPath, home: &DocPath) -> bool {
        self.session.may_hide_a_secret(collection, home)
    }

    fn reached_something_private(&self) -> bool {
        self.reached.is_anything_private()
    }
}

impl<'a> Scripting<'a> {
    pub fn new(
        session: &'a WorkspaceSession,
        ports: &'a SendPorts,
        gate: &'a Gate<'a>,
        path: &'a DocPath,
        stop: &'a StopSwitch,
        on_screen: OnScreen,
    ) -> Self {
        let document = on_screen.holder_of_the_scripts().clone();
        Self {
            session,
            ports,
            gate,
            path,
            stop,
            jar: session.cookie_jar(),
            on_screen,
            set_for_this_run: BTreeMap::new(),
            removed_labels: BTreeSet::new(),
            secrets: Mutex::default(),
            hider: Arc::new(SecretsOfTheSend(Mutex::new(session.secrets_known_now(&[])))),
            reached: Arc::new(Reached::new(document)),
            bytes_of_answers: AtomicUsize::new(0),
            report: Mutex::default(),
        }
    }

    pub fn around<'b>(&'b self, stop: &'b StopSwitch) -> Around<'b> {
        Around {
            scripts: self,
            ..self.session.around(Some(self.ports), stop)
        }
    }

    pub fn asked_by(&self) -> AskedBy<'a> {
        AskedBy {
            path: self.path,
            moves_seen: self.on_screen.moves_seen,
        }
    }

    pub fn secrets(&self) -> Vec<SecretValue> {
        lock(&self.secrets).clone()
    }

    pub fn also_hide(&self, secrets: &[SecretValue]) {
        let mut known = lock(&self.secrets);
        for secret in secrets {
            if !known.contains(secret) {
                known.push(secret.clone());
            }
        }
    }

    pub fn also_hide_the_host_of(&self, url: &str) {
        let spelled_otherwise = spellings_in_the_host(url, &self.secrets());
        self.also_hide(&spelled_otherwise);
    }

    pub fn reached(&self) -> &Reached {
        &self.reached
    }

    pub fn run_before_the_request(&mut self) -> Result<(), SendProblem> {
        for script in self.scripts(ScriptMoment::BeforeRequest) {
            self.check_stop()?;
            let (error, skips_it) = self.run(&script, None);
            let why = match error {
                Some(error) if error.fault == ScriptFault::Stopped => {
                    return Err(self.stopped_by_the_user());
                }
                Some(error) => WhyStopped::Failed(error),
                None if skips_it => WhyStopped::SkippedTheRequest,
                None => continue,
            };
            return Err(SendProblem::ScriptStopped(Box::new(StoppedByScript {
                place: script.place,
                why,
                report: ScriptReport::default(),
            })));
        }
        Ok(())
    }

    pub fn run_after_the_answer(&mut self, asked_at: &str, answer: &Arc<Answer>) {
        let scripts = self.scripts(ScriptMoment::AfterAnswer);
        if !scripts.is_empty() {
            self.reached.an_answer(asked_at, answer);
            self.learn_the_cookies();
        }
        for script in scripts {
            if self.stop.is_stopped() {
                return;
            }
            let (error, _) = self.run(&script, Some(answer.clone()));
            if let Some(error) = error {
                let place = script.place;
                let problem = ScriptProblem { place, error };
                lock(&self.report).problems.push(problem);
            }
        }
    }

    pub fn report(&self) -> ScriptReport {
        let mut report = lock(&self.report).clone();
        for line in &mut report.console {
            line.text = self.hidden(line.text.as_str());
        }
        for test in &mut report.tests {
            test.result = self.hidden_test(test.result.clone());
        }
        for problem in &mut report.problems {
            problem.error = self.hidden_error(problem.error.clone());
        }
        report.visual = report.visual.map(|drawn| self.hidden_visual(drawn));
        report
    }

    pub fn carry_what_scripts_reached(&self, prepared: &mut Prepared) -> Result<(), SendProblem> {
        if !self.reached.is_anything_private() {
            return Ok(());
        }
        let order = &mut prepared.order;
        let to = Address::of(&order.url)?;
        let carried = self.reached.carried_to(&to, &order.settings);
        prepared.deliveries.append(&mut deliveries_to(
            &to,
            &order.settings,
            carried.into_iter().collect(),
            prepared.environment.as_ref(),
        ));
        order.is_payload_private = true;
        order.private_headers = order.headers.iter().map(|(name, _)| name.clone()).collect();
        Ok(())
    }

    fn check_stop(&self) -> Result<(), SendProblem> {
        if self.stop.is_stopped() {
            Err(self.stopped_by_the_user())
        } else {
            Ok(())
        }
    }

    fn stopped_by_the_user(&self) -> SendProblem {
        SendProblem::NotAnswered {
            branch: self.on_screen.head.branch.clone(),
            error: SendError::Stopped,
        }
    }

    fn scripts(&self, moment: ScriptMoment) -> Vec<Script> {
        let Document::Request(request) = &self.on_screen.document else {
            return Vec::new();
        };
        let runs_scripts = request.settings.run_scripts;
        let outside_in = self.on_screen.groups.iter().rev();
        let levels = outside_in.chain([&self.on_screen.own]);
        let scripts = levels.map(|level| Script {
            source: match moment {
                ScriptMoment::BeforeRequest => level.scripts.before_request.clone(),
                ScriptMoment::AfterAnswer => level.scripts.after_response.clone(),
            },
            place: ScriptPlace {
                document: level.path.clone(),
                title: level.title.clone(),
                moment,
            },
        });
        scripts
            .filter(|script| runs_scripts && !script.source.trim().is_empty())
            .collect()
    }

    fn run(&mut self, script: &Script, answer: Option<Arc<Answer>>) -> (Option<ScriptError>, bool) {
        let Document::Request(request) = &self.on_screen.document else {
            return (None, false);
        };
        let order = ScriptOrder {
            name: script.place.title.clone(),
            source: script.source.clone(),
            moment: script.place.moment,
            request: Request::clone(request),
            answer,
            levels_nearest_first: self.levels(),
            info: self.info(),
            limits: ScriptLimits::default(),
        };
        let host = Host {
            scripting: self,
            place: &script.place,
            jar: Arc::new(ScriptJar {
                inner: self.jar.clone(),
                reached: self.reached.clone(),
            }),
        };
        self.tell_the_engine_what_to_hide();
        let outcome = self.ports.scripts.run(&order, &host, self.stop);
        if script.place.moment == ScriptMoment::BeforeRequest {
            self.on_screen.document = Document::Request(Box::new(outcome.request));
        }
        self.keep(&script.place, outcome.changes);
        self.keep_visual(&script.place, outcome.visual);
        for result in outcome.tests {
            self.tell(ScriptEvent::Tested(FinishedTest {
                place: script.place.clone(),
                result: self.hidden_test(result),
            }));
        }
        let error = outcome.error.map(|error| self.hidden_error(error));
        if let Some(error) = error
            .as_ref()
            .filter(|one| one.fault != ScriptFault::Stopped)
        {
            let line = ScriptLine {
                kind: LineKind::Error,
                text: error.to_string(),
                line: error.line,
            };
            self.print(&script.place, line);
        }
        (error, outcome.skips_request)
    }

    fn levels(&self) -> Vec<ScriptLevel> {
        let on_screen = &self.on_screen;
        let run = on_screen.run.iter().map(|(name, value)| {
            let value = match value {
                RunValue::Plain(text) => ResolvedValue::Plain(text.clone()),
                RunValue::Secret(secret) => ResolvedValue::Secret(secret.clone()),
            };
            (name.clone(), value)
        });
        let environment = on_screen.environment.iter();
        let environment = environment.map(|level| (LevelName::Environment, level));
        let groups = on_screen.groups.iter().enumerate().map(|(depth, level)| {
            let is_the_collection =
                (on_screen.collection()).is_some_and(|collection| collection.path == level.path);
            let name = if is_the_collection {
                LevelName::Collection
            } else {
                LevelName::Folder { depth }
            };
            (name, level)
        });
        let global = on_screen.globals.iter();
        let global = global.map(|level| (LevelName::Global, level));
        let in_documents = environment
            .chain(groups)
            .chain(global)
            .map(|(name, level)| {
                let values = LevelValues {
                    variables: &level.variables,
                    locals: &level.locals,
                    secrets: &level.secrets,
                };
                (name, values.all(), Some(level))
            });
        std::iter::once((LevelName::Run, run.collect(), None))
            .chain(in_documents)
            .map(|(name, values, level)| self.level_for_a_script(name, values, level))
            .collect()
    }

    fn level_for_a_script(
        &self,
        name: LevelName,
        values: BTreeMap<VarName, ResolvedValue>,
        level: Option<&Level>,
    ) -> ScriptLevel {
        let set_by_a_script = |name: &VarName| match level {
            Some(level) => level.set_by_a_script(name),
            None => self.set_for_this_run.get(name).cloned(),
        };
        let hides_a_secret = LazyCell::new(|| {
            level.is_some_and(|level| self.may_hide_a_secret(&self.reached.document, &level.path))
        });
        let values = values.into_iter().filter_map(|(name, value)| {
            let text = match value {
                ResolvedValue::Plain(text) => {
                    if let Some(local) = level.and_then(|level| level.locals.get(&name)) {
                        self.note_a_value_in_reach(&local.reach, &hides_a_secret);
                    }
                    text
                }
                ResolvedValue::Secret(secret) => {
                    self.reached.a_secret();
                    secret.expose().to_owned()
                }
                ResolvedValue::SecretNotOnThisComputer => return None,
            };
            let typed = set_by_a_script(&name).filter(|typed| typed.text() == text);
            Some((name.to_string(), typed.unwrap_or(ScriptValue::Text(text))))
        });
        ScriptLevel {
            level: name,
            values: values.collect(),
        }
    }

    fn note_a_value_in_reach(&self, reach: &Reach, hides_a_secret: &impl Deref<Target = bool>) {
        match reach {
            Reach::NothingPrivate => {}
            Reach::Private => self.reached.a_secret(),
            Reach::From(origins) => {
                lock(&self.reached.answers_of).extend(origins.iter().cloned());
            }
            Reach::Unknown if **hides_a_secret => self.reached.a_secret(),
            Reach::Unknown => self.reached.an_unknown_value(),
        }
    }

    fn info(&self) -> ScriptInfo {
        let on_screen = &self.on_screen;
        let outside_in = on_screen.groups.iter().rev();
        let location = outside_in.chain([&on_screen.own]);
        let environment = on_screen.environment.as_ref();
        ScriptInfo {
            request_id: self.path.to_string(),
            request_name: on_screen.own.title.clone(),
            environment_name: environment.map(|level| level.title.clone()),
            location: location.map(|level| level.title.clone()).collect(),
            iteration: 0,
            iterations: 1,
        }
    }

    fn send_for_a_script(
        &self,
        request: &Request,
        set_so_far: &[ValueChange],
        stop: &StopSwitch,
    ) -> Result<Answer, SendProblem> {
        let mut request = request.clone();
        if let Document::Request(own) = &self.on_screen.document {
            request.settings.proxy = own.settings.proxy.clone();
            request.settings.verify_tls = own.settings.verify_tls;
            request.settings.timeout_ms = own.settings.timeout_ms;
        }
        let auth = request.auth.clone();
        let mut on_screen = self.with_what_the_script_set(set_so_far);
        on_screen.document = Document::Request(Box::new(request));
        on_screen.own.auth = auth;
        for level in &mut on_screen.groups {
            level.group.headers.clear();
        }
        on_screen.own.token = SecretMap::new();
        let finder = self.session.state().finder.clone();
        let around = self.around(stop);
        let mut prepared = prepare(&on_screen, &finder, &OnlyRows(self.session), around)?;
        self.carry_what_scripts_reached(&mut prepared)?;
        add_cookies(&self.jar, &mut prepared)?;
        self.gate.pass(&prepared.deliveries, stop)?;
        let not_answered = |error| SendProblem::NotAnswered {
            branch: self.on_screen.head.branch.clone(),
            error,
        };
        if stop.is_stopped() {
            return Err(not_answered(SendError::Stopped));
        }
        self.also_hide(&prepared.secrets);
        self.also_hide_the_host_of(&prepared.order.url);
        let used = self.secrets();
        let traced = Traced::new(self.session, RequestOrigin::Script, self.asked_by(), used);
        let answer = traced.send(self.ports.sender.as_ref(), &prepared.order, stop);
        self.also_hide(&traced.secrets());
        self.tell_the_engine_what_to_hide();
        let answer = answer.map_err(|error| {
            self.reached.a_word_of(&prepared.order.url);
            not_answered(error)
        })?;
        self.reached.an_answer(&prepared.order.url, &answer);
        self.learn_the_cookies();
        let size = answer.body.len();
        let before = self.bytes_of_answers.fetch_add(size, Ordering::Relaxed);
        if before.saturating_add(size) > MOST_BYTES_OF_ANSWERS {
            return Err(SendProblem::AnswersTooLarge(MOST_BYTES_OF_ANSWERS));
        }
        Ok(answer)
    }

    fn learn_the_cookies(&self) {
        let session = self.session;
        session.work_on_private_files(|notices| session.learn_from(&self.jar, notices));
        self.tell_the_engine_what_to_hide();
    }

    pub(super) fn tell_the_engine_what_to_hide(&self) {
        let known = self.session.secrets_known_now(&lock(&self.secrets));
        *lock(&self.hider.0) = known;
    }

    fn print(&self, place: &ScriptPlace, line: ScriptLine) {
        let line = ConsoleLine {
            at: self.session.app.clock.now(),
            place: place.clone(),
            kind: line.kind,
            text: self.session.hide_used(&line.text, &lock(&self.secrets)),
            line: line.line,
        };
        self.session.dev_log.printed(self.asked_by(), line.clone());
        let text = line.text.cut_to_bytes(MOST_BYTES_OF_A_TEXT);
        self.tell(ScriptEvent::Printed(ConsoleLine { text, ..line }));
    }

    fn tell(&self, event: ScriptEvent) {
        {
            let mut report = lock(&self.report);
            match &event {
                ScriptEvent::Printed(_) if report.console.len() >= MOST_LINES => {
                    report.lines_left_out += 1;
                    return;
                }
                ScriptEvent::Printed(line) => report.console.push(line.clone()),
                ScriptEvent::Tested(test) => report.tests.push(test.clone()),
                ScriptEvent::Wrote(value) => report.written.push(value.clone()),
                ScriptEvent::Downloading(_) => {}
            }
        }
        self.ports.watcher.saw(self.path, &event);
    }

    pub(super) fn hidden(&self, text: &str) -> RedactedText {
        let hidden = self.session.hide_used(text, &lock(&self.secrets));
        hidden.cut_to_bytes(MOST_BYTES_OF_A_TEXT)
    }

    fn hidden_test(&self, result: TestResult) -> TestResult {
        TestResult {
            name: self.hidden(&result.name).to_string(),
            verdict: match result.verdict {
                TestVerdict::Failed { reason, line } => TestVerdict::Failed {
                    reason: self.hidden(&reason).to_string(),
                    line,
                },
                verdict @ (TestVerdict::Passed | TestVerdict::Skipped) => verdict,
            },
        }
    }

    fn hidden_error(&self, error: ScriptError) -> ScriptError {
        let hide = |text: String| self.hidden(&text).to_string();
        ScriptError {
            fault: match error.fault {
                ScriptFault::Thrown(text) => ScriptFault::Thrown(hide(text)),
                ScriptFault::Syntax(text) => ScriptFault::Syntax(hide(text)),
                ScriptFault::NotSupported(name) => ScriptFault::NotSupported(hide(name)),
                ScriptFault::Package(refusal) => {
                    ScriptFault::Package(Box::new(self.hidden_refusal(*refusal)))
                }
                fault @ (ScriptFault::RanTooLong(_)
                | ScriptFault::WaitedTooLong(_)
                | ScriptFault::TooMuchMemory(_)
                | ScriptFault::VaultNotAllowed
                | ScriptFault::Stopped) => fault,
            },
            ..error
        }
    }

    fn keep(&mut self, place: &ScriptPlace, changes: Vec<ValueChange>) {
        let mut for_the_disk = ForTheDisk::default();
        let privacy = self.session.privacy();
        let mut written = Vec::new();
        for change in changes {
            let (name, level) = (change.name.clone(), change.level);
            let kept_in = self.keep_one(change, &privacy, &mut for_the_disk);
            written.push((name, level, kept_in));
        }
        for_the_disk.mark(&self.reached.of_a_value());
        let branch = &self.on_screen.head.branch;
        let not_kept = self.session.keep_script_values(branch, for_the_disk);
        for (name, level, kept_in) in written {
            let kept_in = match kept_in {
                KeptIn::LocalFile(document) | KeptIn::SecretFile(document)
                    if not_kept.contains(&document) =>
                {
                    KeptIn::ThisSend
                }
                kept_in => kept_in,
            };
            self.tell(ScriptEvent::Wrote(WrittenValue {
                place: place.clone(),
                name: self.hidden(&name),
                level,
                kept_in,
            }));
        }
    }

    fn keep_one(
        &mut self,
        change: ValueChange,
        privacy: &Privacy,
        for_the_disk: &mut ForTheDisk,
    ) -> KeptIn {
        let known = Redactor::new(lock(&self.secrets).iter());
        let on_screen = &mut self.on_screen;
        let labels = &self.removed_labels;
        let reach = self.reached.of_a_value_on_screen();
        let placed = put_on_screen(privacy, &known, labels, on_screen, &change, reach);
        let Some(Placed {
            name,
            document,
            is_secret,
        }) = placed
        else {
            return KeptIn::Nowhere;
        };
        let Some(value) = change.value else {
            match document {
                None => {
                    self.set_for_this_run.remove(&name);
                }
                Some(document) => {
                    for_the_disk.remove(&document, &name);
                    if is_secret {
                        self.removed_labels.insert((document, name));
                    }
                }
            }
            return KeptIn::Removed;
        };
        if is_secret {
            self.remember_the_secret(name.as_str(), value.text());
        }
        match document {
            None => {
                self.set_for_this_run.insert(name, value);
                KeptIn::ThisSend
            }
            Some(document) if is_secret => {
                for_the_disk.set_secret(&document, &name, &value);
                KeptIn::SecretFile(document)
            }
            Some(document) => {
                for_the_disk.set_plain(&document, &name, value);
                KeptIn::LocalFile(document)
            }
        }
    }

    fn with_what_the_script_set(&self, set_so_far: &[ValueChange]) -> OnScreen {
        let mut on_screen = self.on_screen.clone();
        let privacy = self.session.privacy();
        let mut has_new_secrets = false;
        for change in set_so_far {
            let known = Redactor::new(lock(&self.secrets).iter());
            let labels = &self.removed_labels;
            let reach = self.reached.of_a_value_on_screen();
            let placed = put_on_screen(&privacy, &known, labels, &mut on_screen, change, reach);
            if let (Some(placed), Some(value)) = (placed, &change.value)
                && placed.is_secret
            {
                self.remember_the_secret(placed.name.as_str(), value.text());
                has_new_secrets = true;
            }
        }
        if has_new_secrets {
            self.tell_the_engine_what_to_hide();
        }
        on_screen
    }

    pub(super) fn remember_the_secret(&self, name: &str, text: &str) {
        self.reached.a_secret();
        let secret = SecretValue::new(text);
        if lock(&self.secrets).contains(&secret) {
            return;
        }
        let finder = self.session.state().finder.clone();
        let mut parts = secret_parts_of(name, text, &finder);
        let mut secrets = lock(&self.secrets);
        secrets.push(secret);
        secrets.append(&mut parts);
    }
}

struct Placed {
    name: VarName,
    document: Option<DocPath>,
    is_secret: bool,
}

fn put_on_screen(
    privacy: &Privacy,
    known: &Redactor,
    removed_labels: &BTreeSet<(DocPath, VarName)>,
    on_screen: &mut OnScreen,
    change: &ValueChange,
    reach: Reach,
) -> Option<Placed> {
    let name = VarName::parse(&change.name).ok()?;
    let looks_secret = change.value.as_ref().is_some_and(|value| {
        known.finds_a_secret_in(value.text())
            || privacy.finds_a_secret_in(Some(name.as_str()), value.text())
    });
    let level = match change.level {
        LevelName::Run => {
            match &change.value {
                None => on_screen.run.remove(&name),
                Some(value) if looks_secret => {
                    let secret = RunValue::Secret(SecretValue::new(value.text()));
                    on_screen.run.insert(name.clone(), secret)
                }
                Some(value) => {
                    let plain = RunValue::Plain(value.text().to_owned());
                    on_screen.run.insert(name.clone(), plain)
                }
            };
            return Some(Placed {
                name,
                document: None,
                is_secret: looks_secret,
            });
        }
        LevelName::Environment => on_screen.environment.as_mut()?,
        LevelName::Collection => {
            let mut groups = on_screen.groups.iter_mut();
            groups.find(|level| level.path.kind() == DocKind::Collection)?
        }
        LevelName::Global => on_screen
            .globals
            .get_or_insert_with(|| Level::empty(DocPath::globals())),
        LevelName::Flow | LevelName::Folder { .. } => return None,
    };
    let document = level.path.clone();
    let is_secret = looks_secret
        || removed_labels.contains(&(document.clone(), name.clone()))
        || (level.variables.iter()).any(|one| one.name == name && one.is_secret());
    match &change.value {
        None => level.forget(&name),
        Some(value) if is_secret => level.set_secret(&name, value),
        Some(value) => {
            let value = value.clone();
            level.set_plain(&name, LocalValue { value, reach });
        }
    }
    Some(Placed {
        name,
        document: Some(document),
        is_secret,
    })
}

#[derive(Default)]
pub(super) struct ForTheDisk(BTreeMap<DocPath, (SecretChanges, LocalChanges)>);

impl ForTheDisk {
    fn of(&mut self, document: &DocPath) -> &mut (SecretChanges, LocalChanges) {
        self.0.entry(document.clone()).or_default()
    }

    fn remove(&mut self, document: &DocPath, name: &VarName) {
        let (secrets, locals) = self.of(document);
        for slot in SecretSlot::all_set_by_a_script(name) {
            secrets.set.remove(&slot);
            secrets.remove.insert(slot);
        }
        locals.set.remove(name);
        locals.remove.insert(name.clone());
    }

    fn set_secret(&mut self, document: &DocPath, name: &VarName, value: &ScriptValue) {
        self.remove(document, name);
        let (secrets, _) = self.of(document);
        let slot = SecretSlot::for_a_script_value(name, value);
        secrets.remove.remove(&slot);
        secrets.set.insert(slot, SecretValue::new(value.text()));
    }

    fn set_plain(&mut self, document: &DocPath, name: &VarName, value: ScriptValue) {
        self.remove(document, name);
        let (_, locals) = self.of(document);
        locals.remove.remove(name);
        locals.set.insert(name.clone(), value.into());
    }

    fn mark(&mut self, reach: &Reach) {
        let kept = self.0.values_mut();
        for local in kept.flat_map(|(_, locals)| locals.set.values_mut()) {
            local.reach = reach.clone();
        }
    }
}

impl WorkspaceSession {
    fn secrets_known_now(&self, used: &[SecretValue]) -> SecretsKnownNow {
        SecretsKnownNow {
            used: Redactor::new(used),
            privacy: self.privacy(),
        }
    }

    fn keep_script_values(&self, sent_on: &BranchKey, values: ForTheDisk) -> BTreeSet<DocPath> {
        if values.0.is_empty() {
            return BTreeSet::new();
        }
        self.work_on_private_files(|notices| {
            let mut not_kept = BTreeSet::new();
            let mut documents = Vec::new();
            let mut marked = Vec::new();
            let mut is_marked_elsewhere = false;
            for (document, (secrets, locals)) in values.0 {
                self.make_sure_globals_exist(&document, notices);
                let names = names_set_by(&secrets, &locals);
                let kept = self.documents.change_secrets(&document, secrets);
                let kept = kept.and_then(|()| self.documents.change_locals(&document, locals));
                if let Err(error) = kept {
                    notices.push(Notice::Trouble(error.into()));
                    not_kept.insert(document.clone());
                } else {
                    let mut state = self.state();
                    is_marked_elsewhere |=
                        state.scripts_wrote_elsewhere(sent_on, &document, &names);
                    if state.scripts_wrote(&document, names) {
                        marked.push(document.clone());
                    }
                }
                documents.push(document);
            }
            self.reload(&documents, notices);
            if is_marked_elsewhere || !marked.is_empty() {
                self.state().drop_drafts_that_are_the_file(&marked);
                let _ = self.write_what_waits(notices);
                notices.extend(marked.into_iter().map(Notice::DraftChanged));
            }
            if is_marked_elsewhere {
                notices.push(Notice::BranchesChanged);
            }
            not_kept
        })
    }

    fn make_sure_globals_exist(&self, document: &DocPath, notices: &mut Vec<Notice>) {
        if *document != DocPath::globals() || self.state().documents.contains_key(document) {
            return;
        }
        let job = Job {
            path: document.clone(),
            document: Document::Globals(Globals::default()),
            edited: SecretMap::new(),
            typed_over_scripts: BTreeSet::new(),
            scripts_wrote_last: BTreeSet::new(),
            base: None,
            answers: Answers::default(),
        };
        match self.put(job, notices) {
            Ok(_) => self.base_the_new_draft_on_its_file(document, notices),
            Err(Stopped::Failed(error)) => notices.push(Notice::Trouble(error)),
            Err(Stopped::Outcome(_)) => {}
        }
    }

    fn base_the_new_draft_on_its_file(&self, document: &DocPath, notices: &mut Vec<Notice>) {
        let mut state = self.state();
        let file = state.ready(document).map(|ready| ready.loaded.hash);
        let is_new = |open: &OpenDraft| open.draft.base.is_none();
        if file.is_none() || !state.drafts.get(document).is_some_and(is_new) {
            return;
        }
        state.change_draft(document, |open| open.draft.base = file);
        drop(state);
        let _ = self.write_what_waits(notices);
        notices.push(Notice::DraftChanged(document.clone()));
    }
}

fn names_set_by(secrets: &SecretChanges, locals: &LocalChanges) -> BTreeSet<VarName> {
    let secret = names_set_secretly_by_scripts(&secrets.set);
    locals.set.keys().cloned().chain(secret).collect()
}

impl State {
    fn scripts_wrote(&mut self, document: &DocPath, names: BTreeSet<VarName>) -> bool {
        let ready = self.ready(document).cloned();
        let Some(open) = self.drafts.get(document) else {
            return false;
        };
        let sheet = open.sheet(ready.as_deref());
        let is_in_the_draft = |name: &VarName| {
            sheet.typed_over_scripts.contains(name) || sheet.changes_the_variable(name)
        };
        let names: BTreeSet<VarName> = names.into_iter().filter(is_in_the_draft).collect();
        if names.is_subset(&open.draft.scripts_wrote_last) {
            return false;
        }
        self.change_draft(document, |open| {
            let typed_over = &mut open.draft.typed_over_scripts;
            typed_over.retain(|name| !names.contains(name));
            open.draft.scripts_wrote_last.extend(names);
        });
        true
    }

    fn scripts_wrote_elsewhere(
        &mut self,
        sent_on: &BranchKey,
        document: &DocPath,
        names: &BTreeSet<VarName>,
    ) -> bool {
        let branch = self.followed.now(sent_on);
        if branch == self.head.branch {
            return false;
        }
        let revision = self.next_revision();
        let Some(open) = self.drafts_elsewhere.get_mut(&(branch, document.clone())) else {
            return false;
        };
        if names.is_subset(&open.draft.scripts_wrote_last) {
            return false;
        }
        let typed_over = &mut open.draft.typed_over_scripts;
        typed_over.retain(|name| !names.contains(name));
        open.draft.scripts_wrote_last.extend(names.iter().cloned());
        open.revision = revision;
        self.secrets_changed();
        true
    }

    fn drop_drafts_that_are_the_file(&mut self, documents: &[DocPath]) {
        for document in documents {
            let open = self.drafts.get(document);
            if open
                .is_some_and(|open| self.is_the_file(open, self.ready(document).map(Arc::as_ref)))
            {
                self.drop_draft(document);
            }
        }
    }
}
