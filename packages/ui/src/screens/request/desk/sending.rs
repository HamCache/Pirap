use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_channel::oneshot;
use gpui_kit::{Context, Window};
use pirap_application::ports::{Consent, SendError, StopSwitch};
use pirap_application::{LoginProblem, SendProblem, SentAnswer};
use pirap_domain::{Actor, BranchKey, Delivery, DocPath, Timestamp};

use crate::desk::Desk;
use crate::screens::request::outcome::{Got, Reply};
use crate::shared::Menu;

const TOO_SOON: i64 = 400;
static SENDS: AtomicU64 = AtomicU64::new(0);

const LOOKS_AT_THE_STOP: Duration = Duration::from_millis(50);

pub(super) type TabKey = (BranchKey, DocPath);

struct Asked {
    deliveries: Vec<Delivery>,
    answer: Sender<bool>,
}

struct AskTheUser(UnboundedSender<Asked>);

impl Consent for AskTheUser {
    fn may_deliver(&self, new: &[Delivery], stop: &StopSwitch) -> bool {
        let (answer, answered) = channel();
        let asked = Asked {
            deliveries: new.to_vec(),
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

struct Running {
    id: u64,
    stop: StopSwitch,
    since: Instant,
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

    pub fn question(&self, branch: &BranchKey) -> Option<(&DocPath, &[Delivery])> {
        let running = self.running.iter().filter(|((on, _), _)| on == branch);
        let asked = running.filter_map(|((_, path), running)| {
            let asked = running.asked.as_ref()?;
            Some((running.id, path, asked.deliveries.as_slice()))
        });
        let first = asked.min_by_key(|(id, _, _)| *id)?;
        Some((first.1, first.2))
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

fn reply_of(sent: Result<SentAnswer, SendProblem>) -> Reply {
    match sent {
        Ok(sent) => Reply::Answered(Got::new(sent)),
        Err(
            SendProblem::Login(LoginProblem::Stopped)
            | SendProblem::NotAnswered {
                error: SendError::Stopped,
                ..
            },
        ) => Reply::Stopped,
        Err(problem) => Reply::Failed(problem),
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
            open.request.sends.forget(&key);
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
        let Some(key) = self.key_of_request(&path) else {
            return;
        };
        let now = self.backend.clock.now();
        let since = cx.background_executor().now();
        let ports = self.backend.sending.clone();
        let Some(open) = &mut self.open else {
            return;
        };
        let sends = &mut open.request.sends;
        if sends.running.contains_key(&key) || sends.is_too_soon(&key, now) {
            return;
        }
        let id = SENDS.fetch_add(1, Ordering::Relaxed);
        let stop = StopSwitch::default();
        sends.running.insert(
            key.clone(),
            Running {
                id,
                stop: stop.clone(),
                since,
                asked: None,
            },
        );
        sends.changed.insert(key, now);
        let session = open.session.clone();
        let (tell, mut questions) = unbounded();
        let (finish, finished) = oneshot::channel();
        let work = move || {
            let consent = AskTheUser(tell);
            let sent = session.send(&ports, &path, &Actor::User, &consent, &stop);
            let _ = finish.send(sent);
        };
        let started = thread::Builder::new()
            .name("pirap-send".to_owned())
            .spawn(work);
        if started.is_err() {
            self.toast(
                pirap_components::Toast::Problem(pirap_text::Msg::ToastNotDone),
                cx,
            );
        }
        cx.spawn_in(window, async move |desk, cx| {
            while let Ok(asked) = questions.recv().await {
                let heard = desk.update_in(cx, |desk, window, cx| {
                    desk.hear_the_question(id, asked, window, cx);
                });
                if heard.is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |desk, cx| {
            let Ok(sent) = finished.await else {
                return;
            };
            let _ = desk.update_in(cx, |desk, window, cx| {
                desk.hear_the_answer(id, reply_of(sent), window, cx);
            });
        })
        .detach();
        self.show_requests(window, cx);
    }

    fn hear_the_question(
        &mut self,
        id: u64,
        asked: Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        let sends = &mut open.request.sends;
        let key = sends.key_of(id);
        if let Some(running) = key.and_then(|key| sends.running.get_mut(&key)) {
            running.asked = Some(asked);
            self.show_requests(window, cx);
        }
    }

    fn hear_the_answer(
        &mut self,
        id: u64,
        reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.backend.clock.now();
        let Some(open) = &mut self.open else {
            return;
        };
        let sends = &mut open.request.sends;
        let Some(key) = sends.key_of(id) else {
            return;
        };
        sends.running.remove(&key);
        sends.changed.insert(key.clone(), now);
        sends.replies.insert(key, reply);
        self.show_requests(window, cx);
    }

    pub(super) fn stop_request(
        &mut self,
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
        let sends = &mut open.request.sends;
        if sends.is_too_soon(&key, now) {
            return;
        }
        let Some(running) = sends.running.remove(&key) else {
            return;
        };
        running.stop.stop();
        sends.replies.insert(key.clone(), Reply::Stopped);
        sends.changed.insert(key, now);
        self.show_requests(window, cx);
    }

    pub(super) fn answer_new_host(
        &mut self,
        path: &DocPath,
        is_agreed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.key_of_request(path) else {
            return;
        };
        let open = self.open.as_mut();
        let running = open.and_then(|open| open.request.sends.running.get_mut(&key));
        if let Some(asked) = running.and_then(|running| running.asked.take()) {
            let _ = asked.answer.send(is_agreed);
        }
        self.show_requests(window, cx);
    }
}
