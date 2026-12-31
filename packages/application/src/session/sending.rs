use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use pirap_domain::history::{HeaderLine, SendResult};
use pirap_domain::{
    Actor, Delivery, DocPath, Event, Head, HistoryEntry, RedactedText, Redactor, SecretValue,
};

use super::consent::Gate;
use super::tokens::{Asking, for_a_login};
use super::{Entry, Notice, SessionError, State, WorkspaceSession};
use crate::ports::{
    Answer, Consent, CookieJar, ExternalFileError, Payload, SendError, SendOrder, StopSwitch,
};
use crate::privacy::Privacy;
use crate::sending::{
    FileUse, Level, LoginProblem, OnScreen, Prepared, SendPorts, SendProblem, SentAnswer, prepare,
    with_token,
};

const NEVER_KEPT: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
];

impl State {
    fn level(&self, path: &DocPath) -> Result<Option<Level>, SessionError> {
        if let (Some(Entry::Broken(error)), None) =
            (self.documents.get(path), self.drafts.get(path))
        {
            return Err(error.clone().into());
        }
        Ok(self.sheet(path).map(|sheet| Level::of(path, sheet)))
    }

    pub(super) fn on_screen(&self, path: &DocPath) -> Result<OnScreen, SessionError> {
        let not_open = || SessionError::NotOpen(path.clone());
        let own = self.level(path)?.ok_or_else(not_open)?;
        let document = self.sheet(path).ok_or_else(not_open)?.document.clone();
        let mut groups = Vec::new();
        let mut above = path.enclosing_group();
        while let Some(group) = above {
            groups.extend(self.level(&group)?);
            above = group.enclosing_group();
        }
        let environment = match self.active_environment().cloned() {
            Some(active) => self.level(&active)?,
            None => None,
        };
        Ok(OnScreen {
            head: self.head.clone(),
            document,
            own,
            environment,
            groups,
            globals: self.level(&DocPath::globals())?,
        })
    }
}

struct Told<'a> {
    head: &'a Head,
    order: &'a SendOrder,
    environment: Option<DocPath>,
    used: Redactor,
    waited: Duration,
}

impl Told<'_> {
    fn event(
        &self,
        document: &DocPath,
        result: &Result<Answer, SendProblem>,
        privacy: &Privacy,
    ) -> Event {
        let hide =
            |name: Option<&str>, text: &str| privacy.hide(name, self.used.redact(text).as_str());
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
        let size = |bytes: usize| u64::try_from(bytes).unwrap_or(u64::MAX);
        let answer = result.as_ref().ok();
        let typed_bytes = match &self.order.payload {
            Payload::Bytes { bytes, .. } => size(bytes.len()),
            Payload::Empty | Payload::Form(_) | Payload::Multipart(_) | Payload::Attached(_) => 0,
        };
        let took = answer.map_or(self.waited, |answer| answer.timings.total);
        Event::RequestSent {
            document: document.clone(),
            environment: self.environment.clone(),
            method: hide(None, &self.order.method),
            url: hide(None, &self.order.url),
            headers: lines(answer.map_or(&self.order.headers, |answer| &answer.sent.headers)),
            body_bytes: answer.map_or(typed_bytes, |answer| answer.sent.body_size),
            millis: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
            result: match result {
                Ok(answer) => SendResult::Answered {
                    status: answer.status,
                    reason: hide(None, &answer.reason),
                    headers: lines(&answer.headers),
                    body_bytes: answer.body_size,
                },
                Err(
                    SendProblem::Login(LoginProblem::Stopped)
                    | SendProblem::NotAnswered {
                        error: SendError::Stopped,
                        ..
                    },
                ) => SendResult::Stopped,
                Err(problem) => SendResult::Failed {
                    error: hide(None, &problem.to_string()),
                },
            },
        }
    }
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
        let on_screen = self.state().on_screen(path)?;
        let branch = on_screen.head.branch.clone();
        let gate = Gate::new(self, consent, actor, stop, branch);
        let Prepared {
            mut order,
            login,
            environment,
            deliveries,
            to_the_proxy,
            mut secrets,
            uses_cookies,
        } = self.prepare_to_send(&on_screen, stop)?;
        let at_hand = login.as_ref().map(|login| self.token_at_hand(login));
        let at_hand = at_hand.transpose()?.flatten();
        let jar = uses_cookies.then(|| self.cookie_jar());
        order.cookies = jar.clone().map(|jar| jar as Arc<dyn CookieJar>);
        let started = self.app.clock.now();
        let sign = |order: &mut SendOrder, secrets: &mut Vec<SecretValue>| {
            let Some(login) = &login else {
                return Ok(());
            };
            let token = match at_hand {
                Some(token) => token,
                None => {
                    let asking = Asking {
                        session: self,
                        ports,
                        login,
                        settings: for_a_login(&order.settings),
                        environment: environment.as_ref(),
                        to_the_proxy: &to_the_proxy,
                        gate: &gate,
                        stop,
                    };
                    self.renewed_token(path, &asking)?
                }
            };
            order.credentials = with_token(&login.oauth2, &token);
            secrets.push(token);
            Ok(())
        };
        let not_answered = |error| SendProblem::NotAnswered {
            branch: on_screen.head.branch.clone(),
            error,
        };
        let result = gate
            .pass(&deliveries)
            .and_then(|()| sign(&mut order, &mut secrets))
            .and_then(|()| {
                if stop.is_stopped() {
                    return Err(not_answered(SendError::Stopped));
                }
                ports.sender.send(&order, stop).map_err(not_answered)
            });
        if let Err(problem) = &result
            && is_refused_before_anything_is_sent(problem)
        {
            return Err(problem.clone());
        }
        let waited = self.app.clock.now().as_millis() - started.as_millis();
        let told = Told {
            head: &on_screen.head,
            order: &order,
            environment: environment.clone(),
            used: Redactor::new(&secrets),
            waited: Duration::from_millis(u64::try_from(waited).unwrap_or_default()),
        };
        self.work_on_private_files(|notices| {
            if let Some(jar) = &jar {
                self.learn_from(jar, notices);
            }
            let event = told.event(path, &result, &self.privacy());
            let mut stamp = self.stamp(actor.clone());
            stamp.branch = told.head.branch.clone();
            stamp.commit.clone_from(&told.head.commit);
            self.append_now(HistoryEntry { stamp, event }, notices);
        });
        result.map(|answer| SentAnswer {
            branch: on_screen.head.branch.clone(),
            answer,
        })
    }

    fn prepare_to_send(
        &self,
        on_screen: &OnScreen,
        stop: &StopSwitch,
    ) -> Result<Prepared, SendProblem> {
        let finder = self.state().finder.clone();
        let find_file = |purpose, file: &str| self.chosen_file(purpose, file);
        prepare(on_screen, &finder, &find_file, stop)
    }

    fn chosen_file(&self, purpose: FileUse, file: &str) -> Result<PathBuf, SendProblem> {
        let path = self.root.as_path().join(file);
        if file.is_empty() {
            return Err(SendProblem::FileNotChosen(PathBuf::new()));
        }
        let real = self.app.files.real_file(&path)?;
        let chosen = self.app.store.chosen_files(&self.root);
        let chosen = chosen.map_err(SessionError::from)?;
        if chosen.contains(&purpose.key(&real)) {
            Ok(real)
        } else {
            Err(SendProblem::FileNotChosen(path))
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

    pub(super) fn hidden(&self, text: &str, used: &[SecretValue]) -> String {
        let text = Redactor::new(used).redact(text);
        self.privacy().hide(None, text.as_str()).to_string()
    }
}
