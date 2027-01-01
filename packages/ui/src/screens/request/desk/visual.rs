use std::collections::{BTreeSet, HashMap, VecDeque};
use std::rc::Rc;

use gpui_kit::{Context, Entity, Subscription, Window};
use pirap_application::ports::{PageHost, PageScript, Visual, VisualPage};
use pirap_application::session::{
    HostQuestion, PageAccess, PageAnswerError, RequestMenu, SessionError, WorkspaceSession,
};
use pirap_domain::{Actor, DocPath};

use crate::desk::Desk;
use crate::desk::pages::PageToOpen;
use crate::screens::request::model::{DrawnPage, Home, Page, Question};
use crate::screens::request::outcome::{Got, Reply};
use crate::shared::Menu;

use super::hosts::home_of;

const MOST_QUESTIONS_IN_A_ROW: usize = 3;

#[derive(Default)]
pub(super) struct Visuals {
    pages: HashMap<DocPath, LookedAt>,
    questions: u64,
    jobs: VecDeque<Job>,
    is_working: bool,
    waiting_for_room: Vec<Subscription>,
}

struct LookedAt {
    got: Got,
    drawn: Option<DrawnPage>,
    question: u64,
    questions_left: usize,
    is_looked_at: bool,
}

impl LookedAt {
    fn asks(&self) -> Option<&HostQuestion> {
        let waiting = &self.drawn.as_ref()?.access.waiting;
        waiting.first().filter(|_| self.questions_left > 0)
    }

    fn shown(&self) -> Option<DrawnPage> {
        let mut drawn = self.drawn.clone()?;
        if self.questions_left == 0 {
            let not_asked = std::mem::take(&mut drawn.access.waiting);
            let not_asked = not_asked.into_iter().map(|asked| asked.host);
            drawn.access.denied.extend(not_asked);
        }
        Some(drawn)
    }

    fn goes_on_asking(&mut self) -> bool {
        self.questions_left = MOST_QUESTIONS_IN_A_ROW;
        self.asks().is_some()
    }
}

#[derive(Clone, Copy)]
enum Change {
    Allow,
    Refuse,
    Forget,
}

struct Job {
    path: DocPath,
    got: Got,
    changes: Vec<(PageHost, Change)>,
}

struct Task {
    script: PageScript,
    page: VisualPage,
    changes: Vec<(PageHost, Change)>,
    known: PageAccess,
    opened_with: Option<BTreeSet<PageHost>>,
}

struct Done {
    access: PageAccess,
    page: Option<PageToOpen>,
    trouble: Option<SessionError>,
}

fn page_in(got: &Got) -> Option<(PageScript, &VisualPage)> {
    let drawn = got.scripts.visual.as_ref()?;
    match &drawn.visual {
        Visual::Page(page) => Some((drawn.script(), page)),
        Visual::Problem(_) | Visual::Cleared => None,
    }
}

impl Task {
    fn keep_the_changes(&self, session: &WorkspaceSession) -> Result<(), SessionError> {
        let answer = |host, is_allowed| {
            let kept =
                session.answer_for_a_page(&Actor::User, &self.script, &self.page, host, is_allowed);
            match kept {
                Err(PageAnswerError::Session(error)) => Err(error),
                Ok(()) | Err(PageAnswerError::NotTheUser) => Ok(()),
            }
        };
        for (host, change) in &self.changes {
            match change {
                Change::Allow => answer(host, true)?,
                Change::Refuse => answer(host, false)?,
                Change::Forget => session.take_back_a_page_answer(&self.script, host)?,
            }
        }
        Ok(())
    }

    fn run(self, session: &WorkspaceSession) -> Done {
        let access = self
            .keep_the_changes(session)
            .and_then(|()| session.page_access(&self.script, &self.page));
        let (access, trouble) = match access {
            Ok(access) => (access, None),
            Err(error) => (self.known, Some(error)),
        };
        let is_open = self.opened_with.as_ref() == Some(&access.allowed);
        let page = (!is_open).then(|| PageToOpen {
            document: access.document(&self.page),
            allowed: access.allowed.clone(),
        });
        Done {
            access,
            page,
            trouble,
        }
    }
}

impl Visuals {
    pub fn leave(&mut self) {
        self.pages.clear();
        self.waiting_for_room.clear();
    }

    pub fn keep_those_of(&mut self, menu: &RequestMenu) {
        self.pages
            .retain(|path, _| menu.tabs.iter().any(|tab| tab.path == *path));
    }

    fn page(&self, path: &DocPath, reply: &Reply) -> Option<&LookedAt> {
        let Reply::Answered(got) = reply else {
            return None;
        };
        self.pages.get(path).filter(|page| page.got == *got)
    }

    pub fn drawn(&self, path: &DocPath, reply: &Reply) -> Option<DrawnPage> {
        self.page(path, reply)?.shown()
    }

    pub fn question(&self, session: &WorkspaceSession, shown: &Page) -> Option<Question> {
        let path = &shown.item.path;
        let page = self.page(path, &shown.reply)?;
        let asked = page.asks().filter(|_| page.is_looked_at)?;
        let (script, _) = page_in(&page.got)?;
        let home = home_of(session, path, &script.document);
        let is_of_a_group = matches!(home, Home::Collection(_) | Home::Folder(_));
        Some(Question::PageHost {
            question: page.question,
            name: shown.item.name.clone().into(),
            counts_in: is_of_a_group.then_some(home),
            asked: asked.clone(),
        })
    }

    fn asked(&self, question: u64) -> Option<(DocPath, PageHost)> {
        let mut pages = self.pages.iter();
        let (path, page) = pages.find(|(_, page)| page.question == question)?;
        Some((path.clone(), page.asks()?.host.clone()))
    }

    fn change(&mut self, path: &DocPath, change: impl FnOnce(&mut DrawnPage)) {
        let Some(page) = self.pages.get_mut(path) else {
            return;
        };
        let Some(drawn) = &mut page.drawn else {
            return;
        };
        let asked = |drawn: &DrawnPage| Some(drawn.access.waiting.first()?.host.clone());
        let before = asked(drawn);
        change(drawn);
        if asked(drawn) != before {
            self.questions += 1;
            page.question = self.questions;
        }
    }

    fn look_at(&mut self, path: &DocPath, got: &Got) {
        if let Some(page) = self.pages.get_mut(path).filter(|page| page.got == *got) {
            page.is_looked_at = true;
            return;
        }
        self.questions += 1;
        let page = LookedAt {
            got: got.clone(),
            drawn: None,
            question: self.questions,
            questions_left: MOST_QUESTIONS_IN_A_ROW,
            is_looked_at: true,
        };
        self.pages.insert(path.clone(), page);
        self.jobs.push_back(Job {
            path: path.clone(),
            got: got.clone(),
            changes: Vec::new(),
        });
    }

    fn keep(&mut self, path: &DocPath, changes: Vec<(PageHost, Change)>) -> Option<PageScript> {
        let got = self.pages.get(path)?.got.clone();
        let (script, _) = page_in(&got)?;
        self.pages.retain(|other, page| {
            other == path || page_in(&page.got).is_none_or(|(known, _)| known != script)
        });
        self.jobs.push_back(Job {
            path: path.clone(),
            got,
            changes,
        });
        Some(script)
    }

    fn next(&mut self) -> Option<(DocPath, Got, Task)> {
        if self.is_working {
            return None;
        }
        while let Some(job) = self.jobs.pop_front() {
            let Some((script, page)) = page_in(&job.got) else {
                continue;
            };
            let known = self.pages.get(&job.path);
            let known = known.filter(|page| page.got == job.got);
            let drawn = known.and_then(|page| page.drawn.as_ref());
            let opened = drawn.and_then(|drawn| drawn.to_open.as_ref());
            let task = Task {
                script,
                page: page.clone(),
                changes: job.changes,
                known: drawn.map(|drawn| drawn.access.clone()).unwrap_or_default(),
                opened_with: opened.map(|opened| opened.allowed.clone()),
            };
            self.is_working = true;
            return Some((job.path, job.got, task));
        }
        None
    }

    fn finish(&mut self, path: &DocPath, got: &Got, done: Done) {
        self.is_working = false;
        let is_last = self.jobs.iter().all(|job| job.path != *path);
        let Some(page) = self.pages.get_mut(path) else {
            return;
        };
        if page.got != *got || !is_last {
            return;
        }
        page.drawn.get_or_insert_with(|| DrawnPage {
            to_open: None,
            access: PageAccess::default(),
        });
        self.change(path, |drawn| {
            drawn.access = done.access;
            if let Some(page) = done.page {
                drawn.to_open = Some(Rc::new(page));
            }
        });
    }
}

impl Desk {
    fn visuals(&mut self) -> Option<&mut Visuals> {
        Some(&mut self.open.as_mut()?.request.visuals)
    }

    pub(super) fn look_at_the_page(
        &mut self,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = self.key_of_request(path);
        let Some((key, open)) = key.zip(self.open.as_mut()) else {
            return;
        };
        let Reply::Answered(got) = open.request.sends.reply(&key) else {
            return;
        };
        if page_in(&got).is_none() {
            return;
        }
        open.request.visuals.look_at(path, &got);
        if open
            .request
            .visuals
            .drawn(path, &Reply::Answered(got))
            .is_some()
        {
            self.show_requests(window, cx);
        }
        self.work_on_the_pages(window, cx);
    }

    pub(super) fn look_away_from_the_page(
        &mut self,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self
            .visuals()
            .and_then(|visuals| visuals.pages.get_mut(path));
        if let Some(page) = page {
            page.is_looked_at = false;
            self.show_requests(window, cx);
        }
    }

    pub(super) fn answer_about_a_host(
        &mut self,
        question: u64,
        is_agreed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.backend.clock.now();
        let Some(open) = &mut self.open else {
            return;
        };
        let requests = &mut open.request;
        let Some((path, host)) = requests.visuals.asked(question) else {
            return;
        };
        if is_agreed && !requests.held.can_be_approved(now) {
            return;
        }
        requests.visuals.change(&path, |drawn| {
            drawn.access.waiting.retain(|asked| asked.host != host);
            if is_agreed {
                drawn.access.allowed.insert(host.clone());
            } else {
                drawn.access.denied.insert(host.clone());
            }
        });
        if let Some(page) = requests.visuals.pages.get_mut(&path) {
            page.questions_left -= 1;
        }
        let change = if is_agreed {
            Change::Allow
        } else {
            Change::Refuse
        };
        self.keep_about_the_hosts(&path, vec![(host, change)], window, cx);
    }

    pub(super) fn choose_the_hosts_again(
        &mut self,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self
            .visuals()
            .and_then(|visuals| visuals.pages.get_mut(path));
        if page.is_some_and(LookedAt::goes_on_asking) {
            self.show_requests(window, cx);
            return;
        }
        let drawn = self.drawn_page(path);
        let denied = drawn.map(|drawn| drawn.access.denied.clone());
        let changes = denied.into_iter().flatten();
        let changes = changes.map(|host| (host, Change::Forget)).collect();
        self.keep_about_the_hosts(path, changes, window, cx);
    }

    pub(super) fn stop_the_hosts(
        &mut self,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(visuals) = self.visuals() else {
            return;
        };
        let mut stopped = BTreeSet::new();
        visuals.change(path, |drawn| {
            stopped = std::mem::take(&mut drawn.access.allowed);
            drawn.access.denied.extend(stopped.iter().cloned());
            drawn.to_open = None;
        });
        let changes = stopped.into_iter();
        let changes = changes.map(|host| (host, Change::Refuse)).collect();
        self.keep_about_the_hosts(path, changes, window, cx);
    }

    fn drawn_page(&mut self, path: &DocPath) -> Option<&DrawnPage> {
        self.visuals()?.pages.get(path)?.drawn.as_ref()
    }

    fn keep_about_the_hosts(
        &mut self,
        path: &DocPath,
        changes: Vec<(PageHost, Change)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let script = self
            .visuals()
            .and_then(|visuals| visuals.keep(path, changes));
        if let Some(script) = script {
            let screen = self.shell.read(cx).request.clone();
            screen.update(cx, |screen, _| screen.leave_the_pages_of(&script, path));
        }
        self.show_requests(window, cx);
        self.work_on_the_pages(window, cx);
    }

    fn work_on_the_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, got, task)) = self.visuals().and_then(Visuals::next) else {
            return;
        };
        self.in_background(
            window,
            cx,
            move |session| task.run(session),
            move |desk, mut done, window, cx| {
                if let Some(error) = done.trouble.take() {
                    desk.complain(&error, cx);
                }
                if let Some(visuals) = desk.visuals() {
                    visuals.finish(&path, &got, done);
                }
                desk.show_requests(window, cx);
                desk.work_on_the_pages(window, cx);
            },
        );
    }

    pub(super) fn may_ask_about_a_page(&self, cx: &Context<Self>) -> bool {
        let shell = self.shell.read(cx);
        let open = self.open.as_ref();
        let is_asking = open.is_some_and(|open| open.request.held.is_about_a_page());
        shell.is_at(Menu::Request) && (is_asking || !shell.has_modal_besides_the_requests(cx))
    }

    pub(super) fn wait_for_room(
        &mut self,
        is_waiting: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        fn watch<T: 'static>(
            entity: &Entity<T>,
            window: &mut Window,
            cx: &mut Context<Desk>,
        ) -> Subscription {
            cx.observe_in(entity, window, |desk, _, window, cx| {
                if desk.may_ask_about_a_page(cx) {
                    desk.show_requests(window, cx);
                }
            })
        }
        let is_watching = (self.visuals()).is_some_and(|it| !it.waiting_for_room.is_empty());
        if is_watching == is_waiting {
            return;
        }
        let watching = if is_waiting {
            let shell = self.shell.clone();
            let (branches, cookies, history, environment, settings) = {
                let shell = shell.read(cx);
                (
                    shell.branches.clone(),
                    shell.cookies.clone(),
                    shell.history.clone(),
                    shell.environment.clone(),
                    shell.settings.clone(),
                )
            };
            vec![
                watch(&shell, window, cx),
                watch(&branches, window, cx),
                watch(&cookies, window, cx),
                watch(&history, window, cx),
                watch(&environment, window, cx),
                watch(&settings, window, cx),
            ]
        } else {
            Vec::new()
        };
        if let Some(visuals) = self.visuals() {
            visuals.waiting_for_room = watching;
        }
    }
}
