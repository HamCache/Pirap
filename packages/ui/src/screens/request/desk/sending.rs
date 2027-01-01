use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_channel::oneshot;
use gpui_kit::{Context, Window};
use pirap_application::ports::{Consent, SendError, StopSwitch, VaultQuestion};
use pirap_application::session::WorkspaceSession;
use pirap_application::{LoginProblem, SendPorts, SendProblem};
use pirap_components::Toast;
use pirap_domain::{Actor, BranchKey, Delivery, DocPath, Timestamp};

use pirap_text::Msg;

use super::RequestDesk;
use crate::desk::Desk;
use crate::screens::request::outcome::{Got, Reply};
use crate::shared::Menu;

const TOO_SOON: i64 = 400;
static SENDS: AtomicU64 = AtomicU64::new(0);

const LOOKS_AT_THE_STOP: Duration = Duration::from_millis(50);

pub(super) type TabKey = (BranchKey, DocPath);

pub(super) enum About {
    Hosts(Vec<Delivery>),
    Vault(Box<VaultQuestion>),
}

struct Asked {
    question: u64,
    about: About,
    answer: Sender<bool>,
}

struct AskTheUser(UnboundedSender<Asked>);

impl AskTheUser {
    fn ask(&self, about: About, stop: &StopSwitch) -> bool {
        let (answer, answered) = channel();
        let asked = Asked {
            question: SENDS.fetch_add(1, Ordering::Relaxed),
            about,
            answer,
        };
        if self.0.unbounded_send(asked).is_err() {
            return false;
        }
        loop {
            match answered.recv_timeout(LOOKS_AT_THE_STOP) {
                Ok(is_agreed) => return is_agreed,
                Err(RecvTimeoutError::Timeout) if !stop.is_stopped() => {}
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
            }
        }
    }
}

impl Consent for AskTheUser {
    fn may_deliver(&self, new: &[Delivery], stop: &StopSwitch) -> bool {
        self.ask(About::Hosts(new.to_vec()), stop)
    }

    fn may_use_the_vault(&self, question: &VaultQuestion, stop: &StopSwitch) -> bool {
        self.ask(About::Vault(Box::new(question.clone())), stop)
    }
}

struct Running {
    id: u64,
    stop: StopSwitch,
    since: Instant,
    host: Option<String>,
    asked: Option<Asked>,
}

#[derive(Default)]
pub(super) struct Sends {
    running: HashMap<TabKey, Running>,
    replies: HashMap<TabKey, Reply>,
    changed: HashMap<TabKey, Timestamp>,
}

impl Sends {
    fn is_too_soon(&self, key: &TabKey, now: Timestamp) -> bool {
        let since = |changed: &Timestamp| now.as_millis() - changed.as_millis();
        let since = self.changed.get(key).map(since);
        since.is_some_and(|since| (0..TOO_SOON).contains(&since))
    }

    pub fn reply(&self, key: &TabKey) -> Reply {
        match self.running.get(key) {
            Some(running) => Reply::Sending {
                since: running.since,
            },
            None => self.replies.get(key).cloned().unwrap_or_default(),
        }
    }

    pub fn host(&self, key: &TabKey) -> Option<&Option<String>> {
        self.running.get(key).map(|running| &running.host)
    }

    pub fn answer(&mut self, key: TabKey, reply: Reply) {
        self.replies.insert(key, reply);
    }

    fn running_on(&self, branch: &BranchKey) -> impl Iterator<Item = (&TabKey, &Running)> {
        let running = self.running.iter();
        running.filter(move |((on, _), _)| on == branch)
    }

    fn question(
        &self,
        session: &WorkspaceSession,
        branch: &BranchKey,
    ) -> Option<(u64, &DocPath, &Asked)> {
        let running = self.running_on(branch);
        let running = running.filter(|((_, path), _)| session.request_item(path).is_some());
        let asked = running.filter_map(|((_, path), running)| {
            let asked = running.asked.as_ref()?;
            Some((running.id, path, asked))
        });
        asked.min_by_key(|(id, _, _)| *id)
    }

    pub fn forget(&mut self, key: &TabKey) {
        if let Some(running) = self.running.remove(key) {
            running.stop.stop();
        }
        self.replies.remove(key);
        self.changed.remove(key);
    }

    pub fn rename(&mut self, from: &TabKey, to: &TabKey) {
        let running = self.running.remove(from);
        self.running.extend(running.map(|one| (to.clone(), one)));
        let reply = self.replies.remove(from);
        self.replies.extend(reply.map(|one| (to.clone(), one)));
        let changed = self.changed.remove(from);
        self.changed.extend(changed.map(|one| (to.clone(), one)));
    }

    pub fn follow(&mut self, from: &BranchKey, to: &BranchKey) {
        let mut kept: Vec<TabKey> = self.running.keys().cloned().collect();
        kept.extend(self.replies.keys().cloned());
        kept.extend(self.changed.keys().cloned());
        kept.sort();
        kept.dedup();
        for (branch, path) in kept {
            if branch == *from {
                self.rename(&(branch, path.clone()), &(to.clone(), path));
            }
        }
    }

    fn key_of(&self, id: u64) -> Option<TabKey> {
        let mut running = self.running.iter();
        let found = running.find(|(_, running)| running.id == id);
        found.map(|(key, _)| key.clone())
    }
}

impl Drop for Sends {
    fn drop(&mut self) {
        for running in self.running.values() {
            running.stop.stop();
        }
    }
}

pub(super) fn why_not(problem: SendProblem) -> Reply {
    match problem {
        SendProblem::Login(LoginProblem::Stopped)
        | SendProblem::NotAnswered {
            error: SendError::Stopped,
            ..
        } => Reply::Stopped,
        problem => Reply::Failed(problem),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    Send,
    GetToken,
    LoadSchema,
}

impl RequestDesk {
    pub(super) fn forget_the_runs(&mut self, key: &TabKey) {
        for runs in [&mut self.sends, &mut self.tokens, &mut self.schemas] {
            runs.forget(key);
        }
    }

    pub(super) fn rename_the_runs(&mut self, from: &TabKey, to: &TabKey) {
        for runs in [&mut self.sends, &mut self.tokens, &mut self.schemas] {
            runs.rename(from, to);
        }
    }

    pub(crate) fn follow_the_runs(&mut self, from: &BranchKey, to: &BranchKey) {
        for runs in [&mut self.sends, &mut self.tokens, &mut self.schemas] {
            runs.follow(from, to);
        }
    }

    fn runs(&mut self, work: Work) -> &mut Sends {
        match work {
            Work::Send => &mut self.sends,
            Work::GetToken => &mut self.tokens,
            Work::LoadSchema => &mut self.schemas,
        }
    }

    fn first_asking(&mut self, key: &TabKey) -> Option<(Work, &mut Running)> {
        let runs = [
            (Work::Send, &mut self.sends),
            (Work::GetToken, &mut self.tokens),
            (Work::LoadSchema, &mut self.schemas),
        ];
        let asking = runs.into_iter().filter_map(|(work, runs)| {
            let running = runs.running.get_mut(key)?;
            running.asked.is_some().then_some((work, running))
        });
        asking.min_by_key(|(_, running)| running.id)
    }

    pub(super) fn forget_deleted_requests(
        &mut self,
        session: &WorkspaceSession,
        branch: &BranchKey,
    ) {
        let running = [&self.sends, &self.tokens, &self.schemas].into_iter();
        let keys = running.flat_map(|runs| runs.running_on(branch).map(|(key, _)| key));
        let is_deleted =
            |(_, path): &&TabKey| !path.is_unsaved() && session.request_item(path).is_none();
        let deleted: Vec<TabKey> = keys.filter(is_deleted).cloned().collect();
        if deleted.is_empty() || session.current_branch() != *branch {
            return;
        }
        for key in &deleted {
            self.forget_the_runs(key);
        }
    }

    pub(super) fn first_question(
        &self,
        session: &WorkspaceSession,
        branch: &BranchKey,
    ) -> Option<(u64, &DocPath, &About)> {
        let asked = [&self.sends, &self.tokens, &self.schemas].into_iter();
        let first = asked.filter_map(|runs| runs.question(session, branch));
        let (_, path, asked) = first.min_by_key(|(id, _, _)| *id)?;
        Some((asked.question, path, &asked.about))
    }
}

impl Desk {
    fn key_of_request(&self, path: &DocPath) -> Option<TabKey> {
        let open = self.open.as_ref()?;
        Some((open.branch.clone(), path.clone()))
    }

    pub(super) fn forget_the_send(&mut self, path: &DocPath) {
        let key = self.key_of_request(path);
        if let (Some(key), Some(open)) = (key, &mut self.open) {
            open.request.forget_the_runs(&key);
        }
    }

    pub(super) fn open_the_environment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self
            .open
            .as_ref()
            .and_then(|open| open.session.overview().active_environment);
        self.shell
            .update(cx, |shell, cx| shell.show(Menu::Environment, cx));
        if let Some(active) = active {
            self.show_environment(active, window, cx);
        }
    }

    pub(super) fn send_request(
        &mut self,
        path: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run(
            Work::Send,
            path,
            |session, ports, path, consent, stop| {
                session.send(ports, path, &Actor::User, consent, stop)
            },
            |sent| match sent {
                Ok(sent) => Reply::Answered(Got::new(sent)),
                Err(problem) => why_not(problem),
            },
            window,
            cx,
        );
    }

    pub(super) fn get_token(&mut self, path: DocPath, window: &mut Window, cx: &mut Context<Self>) {
        self.run(
            Work::GetToken,
            path,
            |session, ports, path, consent, stop| {
                session.get_token(ports, path, &Actor::User, consent, stop)
            },
            |token| token.map_or_else(why_not, |_| Reply::NotSent),
            window,
            cx,
        );
    }

    pub(super) fn run<T: Send + 'static>(
        &mut self,
        which: Work,
        path: DocPath,
        work: impl FnOnce(&WorkspaceSession, &SendPorts, &DocPath, &dyn Consent, &StopSwitch) -> T
        + Send
        + 'static,
        reply_of: fn(T) -> Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.key_of_request(&path) else {
            return;
        };
        let now = self.backend.clock.now();
        let since = cx.background_executor().now();
        let ports = self.backend.sending.clone();
        let Some(open) = &mut self.open else {
            return;
        };
        let session = open.session.clone();
        let around = session.around_request(&*ports.sender, &path);
        let host = around.and_then(|around| around.host);
        let runs = open.request.runs(which);
        if runs.running.contains_key(&key) || runs.is_too_soon(&key, now) {
            return;
        }
        let id = SENDS.fetch_add(1, Ordering::Relaxed);
        let stop = StopSwitch::default();
        let running = Running {
            id,
            stop: stop.clone(),
            since,
            host,
            asked: None,
        };
        runs.running.insert(key.clone(), running);
        runs.changed.insert(key.clone(), now);
        let (tell, mut questions) = unbounded();
        let (finish, finished) = oneshot::channel();
        let started = thread::Builder::new()
            .name("pirap-send".to_owned())
            .spawn(move || {
                let consent = AskTheUser(tell);
                let _ = finish.send(work(&session, &ports, &path, &consent, &stop));
            });
        if started.is_err() {
            if let Some(open) = &mut self.open {
                open.request.runs(which).running.remove(&key);
            }
            self.toast(Toast::Problem(Msg::ToastNotDone), cx);
            self.show_requests(window, cx);
            return;
        }
        cx.spawn_in(window, async move |desk, cx| {
            while let Ok(asked) = questions.recv().await {
                let heard = desk.update_in(cx, |desk, window, cx| {
                    desk.hear_the_question(which, id, asked, window, cx);
                });
                if heard.is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |desk, cx| {
            let Ok(ended) = finished.await else {
                return;
            };
            let _ = desk.update_in(cx, |desk, window, cx| {
                desk.hear_the_end(which, id, reply_of(ended), window, cx);
            });
        })
        .detach();
        self.show_requests(window, cx);
    }

    fn hear_the_question(
        &mut self,
        which: Work,
        id: u64,
        asked: Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        let runs = open.request.runs(which);
        let key = runs.key_of(id);
        if let Some(running) = key.and_then(|key| runs.running.get_mut(&key)) {
            running.asked = Some(asked);
            self.show_requests(window, cx);
        }
    }

    fn hear_the_end(
        &mut self,
        which: Work,
        id: u64,
        reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.backend.clock.now();
        let Some(open) = &mut self.open else {
            return;
        };
        let runs = open.request.runs(which);
        let Some(key) = runs.key_of(id) else {
            return;
        };
        runs.running.remove(&key);
        runs.changed.insert(key.clone(), now);
        runs.replies.insert(key, reply);
        self.show_requests(window, cx);
    }

    pub(super) fn stop_run(
        &mut self,
        which: Work,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.backend.clock.now();
        let Some(key) = self.key_of_request(path) else {
            return;
        };
        let Some(open) = &mut self.open else {
            return;
        };
        let runs = open.request.runs(which);
        if runs.is_too_soon(&key, now) {
            return;
        }
        let Some(running) = runs.running.remove(&key) else {
            return;
        };
        running.stop.stop();
        runs.replies.insert(key.clone(), Reply::Stopped);
        runs.changed.insert(key, now);
        self.show_requests(window, cx);
    }

    pub(super) fn stop_the_asking(
        &mut self,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.key_of_request(path) else {
            return;
        };
        let Some(open) = &mut self.open else {
            return;
        };
        if let Some((work, _)) = open.request.first_asking(&key) {
            self.stop_run(work, path, window, cx);
        }
    }

    pub(super) fn answer_the_send(
        &mut self,
        question: u64,
        is_agreed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.backend.clock.now();
        if let Some(open) = &mut self.open {
            let asked = open.request.first_question(&open.session, &open.branch);
            let asked = asked.filter(|(asked_now, _, _)| *asked_now == question);
            let Some((_, path, _)) = asked else {
                return;
            };
            let key = (open.branch.clone(), path.clone());
            if is_agreed && !open.request.held.can_be_approved(now) {
                return;
            }
            open.request.held.answered(now);
            let first = open.request.first_asking(&key);
            if let Some(asked) = first.and_then(|(_, running)| running.asked.take()) {
                let _ = asked.answer.send(is_agreed);
            }
        }
        self.show_requests(window, cx);
    }
}
