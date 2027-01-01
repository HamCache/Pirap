use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pirap_domain::history::{HeaderLine, NotSentBecause, SendResult, TestCount};
use pirap_domain::request::{Body, Request};
use pirap_domain::{
    Actor, Delivery, DocPath, Document, Event, Head, HistoryEntry, KeptBodies, RedactedText,
    Redactor, SecretValue, spellings_in_the_host,
};

use super::consent::Gate;
use super::cookies::add_cookies;
use super::dev_log::{AskedBy, RequestOrigin, Traced};
use super::scripts::{Reached, Scripting};
use super::sent_bodies::{Hiding, WhatWasSent};
use super::tokens::{Asking, for_a_login};
use super::variable_card::groups_around;
use super::{Entry, Notice, SessionError, State, WorkspaceSession};
use crate::ports::{Answer, Consent, ExternalFileError, Payload, SendError, SendOrder, StopSwitch};
use crate::sending::{
    Around, FileUse, Level, LoginProblem, OnScreen, Prepared, SendPorts, SendProblem, SentAnswer,
    WhyStopped, as_sent, hosts_of, prepare, with_token,
};

const NEVER_KEPT: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
];

impl State {
    fn level(&self, path: &DocPath) -> Result<Option<Level>, SessionError> {
        if let Some(Entry::Broken(error)) = self.documents.get(path) {
            return Err(error.clone().into());
        }
        Ok(self.sheet(path).map(|sheet| Level::of(path, sheet)))
    }

    pub(super) fn on_screen(&self, path: &DocPath) -> Result<OnScreen, SessionError> {
        let not_open = || SessionError::NotOpen(path.clone());
        let own = self.level(path)?.ok_or_else(not_open)?;
        let document = self.sheet(path).ok_or_else(not_open)?.document.clone();
        let mut groups = Vec::new();
        for group in groups_around(path) {
            groups.extend(self.level(&group)?);
        }
        let environment = match self.active_environment().cloned() {
            Some(active) => self.level(&active)?,
            None => None,
        };
        Ok(OnScreen {
            moves_seen: self.moves.count(),
            head: self.head.clone(),
            document,
            own,
            environment,
            groups,
            globals: self.level(&DocPath::globals())?,
            run: BTreeMap::new(),
        })
    }
}

pub(super) struct Signing<'a> {
    pub ports: &'a SendPorts,
    pub gate: &'a Gate<'a>,
    pub asked_by: AskedBy<'a>,
    pub reached: Option<&'a Reached>,
    pub stop: &'a StopSwitch,
}

struct Told {
    head: Head,
    environment: Option<DocPath>,
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body_bytes: u64,
    written_headers: Vec<(String, String)>,
    payload: Payload,
    is_graphql: bool,
    used: Vec<SecretValue>,
    waited: Duration,
    tests: Option<TestCount>,
    is_worth_an_entry: bool,
}

impl Told {
    fn of(on_screen: &OnScreen, request: &Request) -> Self {
        Self {
            head: on_screen.head.clone(),
            environment: on_screen
                .environment
                .as_ref()
                .map(|level| level.path.clone()),
            method: request.method.trim().to_owned(),
            url: request.url.clone(),
            headers: Vec::new(),
            body_bytes: 0,
            written_headers: Vec::new(),
            payload: Payload::Empty,
            is_graphql: false,
            used: Vec::new(),
            waited: Duration::ZERO,
            tests: None,
            is_worth_an_entry: false,
        }
    }

    fn see(&mut self, order: &SendOrder, document: &Document) {
        self.written_headers.clone_from(&order.headers);
        self.payload.clone_from(&order.payload);
        self.is_graphql = matches!(
            document,
            Document::Request(request) if matches!(request.body, Body::GraphQl(_))
        );
        self.method.clone_from(&order.method);
        self.url.clone_from(&order.url);
        self.headers.clone_from(&order.headers);
        self.body_bytes = match &order.payload {
            Payload::Bytes { bytes, .. } => size(bytes.len()),
            Payload::Empty | Payload::Form(_) | Payload::Multipart(_) | Payload::Attached(_) => 0,
        };
        self.is_worth_an_entry = true;
    }

    fn event(
        &self,
        document: &DocPath,
        result: &Result<Arc<Answer>, SendProblem>,
        hiding: &Hiding<'_>,
    ) -> Event {
        let hide = |name: Option<&str>, text: &str| hiding.text(name, text);
        let lines = |headers: &[(String, String)]| {
            let line = |(name, value): &(String, String)| HeaderLine {
                name: hide(None, name),
                value: if NEVER_KEPT.contains(&name.to_ascii_lowercase().as_str()) {
                    RedactedText::hidden()
                } else {
                    hide(Some(name), value)
                },
            };
            headers.iter().map(line).collect::<Vec<_>>()
        };
        let answer = result.as_ref().ok();
        let took = answer.map_or(self.waited, |answer| answer.timings.total);
        Event::RequestSent {
            document: document.clone(),
            environment: self.environment.clone(),
            method: hide(None, &self.method),
            url: hide(None, &self.url),
            headers: lines(answer.map_or(&self.headers, |answer| &answer.sent.headers)),
            body_bytes: answer.map_or(self.body_bytes, |answer| answer.sent.body_size),
            millis: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
            result: match result {
                Ok(answer) => SendResult::Answered {
                    status: answer.status,
                    reason: hide(None, &answer.reason),
                    headers: lines(&answer.headers),
                    body_bytes: answer.body_size,
                },
                Err(problem) => what_happened(problem, |text| hide(None, text)),
            },
            tests: self.tests,
        }
    }

    fn bodies(&self, result: &Result<Arc<Answer>, SendProblem>, hiding: &Hiding<'_>) -> KeptBodies {
        let sent = WhatWasSent {
            headers: &self.written_headers,
            payload: &self.payload,
            is_graphql: self.is_graphql,
        };
        hiding.bodies(&sent, result.as_ref().ok().map(AsRef::as_ref))
    }
}

fn size(bytes: usize) -> u64 {
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

fn what_happened(
    problem: &SendProblem,
    hide: impl Fn(&str) -> RedactedText,
) -> SendResult<RedactedText> {
    let because = match problem {
        SendProblem::Login(LoginProblem::Stopped)
        | SendProblem::NotAnswered {
            error: SendError::Stopped,
            ..
        } => return SendResult::Stopped,
        SendProblem::NotAgreed(deliveries) => NotSentBecause::NobodyAgreed {
            hosts: hosts_of(deliveries).iter().map(|host| hide(host)).collect(),
        },
        SendProblem::ScriptStopped(stopped) => match &stopped.why {
            WhyStopped::Failed(error) => NotSentBecause::ScriptFailed {
                script: hide(&stopped.place.title),
                line: error.line,
                error: hide(&error.to_string()),
            },
            WhyStopped::SkippedTheRequest => NotSentBecause::ScriptSkippedIt {
                script: hide(&stopped.place.title),
            },
        },
        problem => {
            return SendResult::Failed {
                error: hide(&problem.to_string()),
            };
        }
    };
    SendResult::NotSent { because }
}

fn is_refused_before_anything_is_sent(problem: &SendProblem) -> bool {
    matches!(
        problem,
        SendProblem::Login(
            LoginProblem::NeedsToken | LoginProblem::TokenIsOver | LoginProblem::NotFilled(_)
        )
    )
}

impl WorkspaceSession {
    pub fn send(
        &self,
        ports: &SendPorts,
        path: &DocPath,
        actor: &Actor,
        consent: &dyn Consent,
        stop: &StopSwitch,
    ) -> Result<SentAnswer, SendProblem> {
        let _under_way = self.sends_under_way.begin();
        let on_screen = self.state().on_screen(path)?;
        let Document::Request(request) = &on_screen.document else {
            return Err(SendProblem::NotARequest(path.clone()));
        };
        let branch = on_screen.head.branch.clone();
        let mut told = Told::of(&on_screen, request);
        let gate = Gate::new(self, consent, actor, branch.clone());
        let mut scripting = Scripting::new(self, ports, &gate, path, stop, on_screen);
        let started = self.app.clock.now();
        let result = self.send_between_scripts(&mut scripting, &mut told);
        let waited = self.app.clock.now().as_millis() - started.as_millis();
        told.waited = Duration::from_millis(u64::try_from(waited).unwrap_or_default());
        self.work_on_private_files(|notices| self.learn_from(&scripting.jar, notices));
        told.used.append(&mut scripting.secrets());
        told.used
            .extend(spellings_in_the_host(&told.url, &told.used));
        self.dev_log.learned(&told.used);
        let report = scripting.report();
        told.tests = report.count_of_tests();
        self.work_on_private_files(|notices| {
            let is_refused = result
                .as_ref()
                .is_err_and(is_refused_before_anything_is_sent);
            if told.is_worth_an_entry && !is_refused {
                let hiding = Hiding {
                    used: Redactor::new(&told.used),
                    privacy: &self.privacy(),
                    folder: &self.folder,
                };
                let event = told.event(path, &result, &hiding);
                let bodies = Some(told.bodies(&result, &hiding));
                let mut stamp = self.stamp(actor.clone());
                stamp.branch = told.head.branch.clone();
                stamp.commit.clone_from(&told.head.commit);
                self.append_now(
                    HistoryEntry {
                        stamp,
                        event,
                        bodies,
                    },
                    notices,
                );
            }
        });
        match result {
            Ok(answer) => Ok(SentAnswer {
                branch,
                answer: Arc::unwrap_or_clone(answer),
                scripts: report,
            }),
            Err(SendProblem::ScriptStopped(mut stopped)) => {
                stopped.report = report;
                Err(SendProblem::ScriptStopped(stopped))
            }
            Err(problem) => Err(problem),
        }
    }

    fn send_between_scripts(
        &self,
        scripting: &mut Scripting<'_>,
        told: &mut Told,
    ) -> Result<Arc<Answer>, SendProblem> {
        let ran = scripting.run_before_the_request();
        told.is_worth_an_entry = ran.is_err();
        ran?;
        let mut prepared =
            self.prepare_to_send(&scripting.on_screen, scripting.around(scripting.stop))?;
        scripting.carry_what_scripts_reached(&mut prepared)?;
        told.see(&prepared.order, &scripting.on_screen.document);
        told.used.append(&mut prepared.secrets);
        if prepared.uses_cookies {
            add_cookies(&scripting.jar, &mut prepared)?;
        }
        let signing = Signing {
            ports: scripting.ports,
            gate: scripting.gate,
            asked_by: scripting.asked_by(),
            reached: Some(scripting.reached()),
            stop: scripting.stop,
        };
        let token = self.sign_when_agreed(&signing, &mut prepared)?;
        told.used.extend(token);
        scripting.also_hide(&told.used);
        scripting.also_hide_the_host_of(&prepared.order.url);
        let not_answered = |error| SendProblem::NotAnswered {
            branch: told.head.branch.clone(),
            error,
        };
        scripting.ports.watcher.is_sending(scripting.path);
        if scripting.stop.is_stopped() {
            return Err(not_answered(SendError::Stopped));
        }
        let sender = scripting.ports.sender.as_ref();
        let traced = Traced::new(
            self,
            RequestOrigin::Send,
            signing.asked_by,
            scripting.secrets(),
        );
        let answer = traced.send(sender, &prepared.order, scripting.stop);
        scripting.also_hide(&traced.secrets());
        let answer = Arc::new(answer.map_err(not_answered)?);
        if let Document::Request(request) = &scripting.on_screen.document {
            let sent = as_sent(request, &prepared.order);
            scripting.on_screen.document = Document::Request(Box::new(sent));
        }
        scripting.run_after_the_answer(&prepared.order.url, &answer);
        Ok(answer)
    }

    pub(super) fn sign_when_agreed(
        &self,
        signing: &Signing<'_>,
        prepared: &mut Prepared,
    ) -> Result<Option<SecretValue>, SendProblem> {
        let login = prepared.login.as_deref();
        let at_hand = login.map(|login| self.token_at_hand(login)).transpose()?;
        let stop = signing.stop;
        signing.gate.pass(&prepared.deliveries, stop)?;
        let Some(login) = login else {
            return Ok(None);
        };
        let token = match at_hand.flatten() {
            Some(token) => token,
            None => {
                let asking = Asking {
                    session: self,
                    ports: signing.ports,
                    login,
                    settings: for_a_login(&prepared.order.settings),
                    environment: prepared.environment.as_ref(),
                    to_the_proxy: &prepared.to_the_proxy,
                    gate: signing.gate,
                    reached: signing.reached,
                    stop,
                    asked_by: signing.asked_by,
                };
                self.renewed_token(signing.asked_by.path, &asking)?
            }
        };
        prepared.order.credentials = with_token(&login.oauth2, &token);
        Ok(Some(token))
    }

    pub(super) fn around<'a>(
        &'a self,
        ports: Option<&'a SendPorts>,
        stop: &'a StopSwitch,
    ) -> Around<'a> {
        Around {
            scripts: self,
            stop,
            now: self.app.clock.now(),
            random: ports.map(|ports| &*ports.random),
        }
    }

    pub(super) fn prepare_to_send(
        &self,
        on_screen: &OnScreen,
        around: Around<'_>,
    ) -> Result<Prepared, SendProblem> {
        let finder = self.state().finder.clone();
        let mut prepared = prepare(on_screen, &finder, self, around)?;
        let deliveries = std::mem::take(&mut prepared.deliveries).into_iter();
        let seen_from_here = deliveries.map(|delivery| Delivery {
            what: delivery.what.seen_from(&self.folder),
            ..delivery
        });
        prepared.deliveries = seen_from_here.collect();
        Ok(prepared)
    }

    pub(super) fn chosen_file(&self, purpose: FileUse, file: &str) -> Result<PathBuf, SendProblem> {
        let path = self.root.as_path().join(file);
        if file.is_empty() {
            return Err(SendProblem::FileNotChosen(purpose, PathBuf::new()));
        }
        let real = self.app.files.real_file(&path)?;
        let chosen = self.app.store.chosen_files(&self.root);
        let chosen = chosen.map_err(SessionError::from)?;
        if chosen.contains(&purpose.key(&real)) {
            Ok(real)
        } else {
            Err(SendProblem::FileNotChosen(purpose, path))
        }
    }

    pub fn choose_file(&self, purpose: FileUse, file: &Path) -> Result<String, SessionError> {
        let real = self.app.files.real_file(file)?;
        let inside = file.strip_prefix(self.root.as_path());
        let inside = inside.or_else(|_| real.strip_prefix(&self.folder));
        let written = inside.unwrap_or(file).to_str();
        let written = written.ok_or_else(|| ExternalFileError::Io {
            path: file.to_owned(),
            kind: std::io::ErrorKind::InvalidFilename,
        })?;
        let key = purpose.key(&real);
        self.app.store.choose_file(&self.root, key)?;
        Ok(written.to_owned())
    }

    pub(super) fn remember_deliveries(&self, deliveries: &[Delivery], notices: &mut Vec<Notice>) {
        let store = &self.app.store;
        let remembered = store.known_deliveries(&self.root).and_then(|known| {
            let keys = deliveries.iter().map(Delivery::key);
            let mut new = keys.filter(|key| !known.contains(key));
            new.try_for_each(|key| store.remember_delivery(&self.root, key))
        });
        if let Err(error) = remembered {
            notices.push(Notice::Trouble(error.into()));
        }
    }

    pub(super) fn hide_header(
        &self,
        name: &str,
        value: &str,
        used: &[SecretValue],
    ) -> RedactedText {
        if NEVER_KEPT
            .iter()
            .any(|kept| name.eq_ignore_ascii_case(kept))
        {
            return RedactedText::hidden();
        }
        let value = Redactor::new(used).redact(value);
        self.privacy().hide(Some(name), value.as_str())
    }

    pub(super) fn hide_used(&self, text: &str, used: &[SecretValue]) -> RedactedText {
        let text = Redactor::new(used).redact(text);
        self.privacy().hide(None, text.as_str())
    }
}
