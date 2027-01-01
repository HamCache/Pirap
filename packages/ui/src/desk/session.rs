use std::sync::Arc;
use std::time::Duration;

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use gpui_kit::{AppContext as _, Context, Task, Window};
use pirap_application::ports::ExposedFile;
use pirap_application::session::{Notice, NoticeSink, SessionError, WorkspaceSession};

use pirap_components::Toast;
use pirap_domain::{BranchKey, DocKind, DocPath};
use pirap_text::{Msg, digits};

use super::{Desk, trouble};
use crate::screens::branch_name;
use crate::screens::branches::desk::BranchDesk;
use crate::screens::environment::desk::EnvironmentDesk;
use crate::screens::git::desk::GitDesk;
use crate::screens::history::desk::HistoryDesk;
use crate::screens::leaving::desk::Arrival;
use crate::screens::request::desk::RequestDesk;
use crate::screens::settings::model::SettingsPage;
use crate::shared::{Menu, document_name};

const REGULAR_WORK: Duration = Duration::from_secs(60 * 60);

pub(crate) struct Open {
    pub session: Arc<WorkspaceSession>,
    pub branch: BranchKey,
    pub environment: EnvironmentDesk,
    pub branches: BranchDesk,
    pub history: HistoryDesk,
    pub git: GitDesk,
    pub request: RequestDesk,
    needs_flush: bool,
    flushing: bool,
    _listening: Task<()>,
    _regular_work: Task<()>,
}

pub(crate) type Inbox = UnboundedReceiver<Notice>;

pub(crate) fn line() -> (NoticeSink, Inbox) {
    let (sender, inbox) = unbounded();
    let sink = move |notice| {
        let _ = sender.unbounded_send(notice);
    };
    (Arc::new(sink), inbox)
}

fn may_change_which_files_are_there(notice: &Notice) -> bool {
    matches!(
        notice,
        Notice::DocumentsChanged(_) | Notice::WorktreeChanged | Notice::BranchFollowed(_)
    )
}

impl Desk {
    pub(crate) fn start(&mut self, arrival: Arrival, window: &mut Window, cx: &mut Context<Self>) {
        let Arrival {
            session,
            sight,
            found,
            mut inbox,
        } = arrival;
        let mut early = Vec::new();
        while let Ok(notice) = inbox.try_recv() {
            early.push(notice);
        }
        let listening = cx.spawn_in(window, async move |desk, cx| {
            while let Ok(first) = inbox.recv().await {
                let mut notices = vec![first];
                while let Ok(next) = inbox.try_recv() {
                    notices.push(next);
                }
                let heard = desk.update_in(cx, |desk, window, cx| desk.hear(notices, window, cx));
                if heard.is_err() {
                    return;
                }
            }
        });
        let working = session.clone();
        let regular_work = cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(REGULAR_WORK).await;
                let session = working.clone();
                let work = cx.background_spawn(async move { session.do_regular_work() });
                let _ = work.await;
            }
        });
        self.keep_the_last_edit(cx);
        let root = session.root().clone();
        self.settings_model.workspace = Some(root.folder_name().into());
        self.settings_model.stored = None;
        self.settings_model.is_unread = false;
        self.settings_model.clears = None;
        self.settings_model.cleared = None;
        self.settings_model.lower = None;
        let dev_tools = self.shell.read(cx).dev_tools.clone();
        dev_tools.update(cx, |tools, cx| tools.attach(session.clone(), cx));
        let before = self.open.replace(Open {
            branch: sight.overview.head.branch.clone(),
            environment: EnvironmentDesk::new(sight, found, &root),
            branches: BranchDesk::default(),
            history: HistoryDesk::default(),
            git: GitDesk::default(),
            request: RequestDesk::default(),
            session,
            needs_flush: false,
            flushing: false,
            _listening: listening,
            _regular_work: regular_work,
        });
        if let Some(before) = before {
            Self::close_in_background(before.session, cx);
        }
        self.shell.update(cx, |shell, cx| shell.enter(root, cx));
        self.show_settings(window, cx);
        self.show_environments(window, cx);
        self.show_requests(window, cx);
        self.show_git(window, cx);
        self.load_branches(window, cx);
        let menu = self.shell.read(cx).menu();
        self.opened_menu(menu, window, cx);
        let page = self.shell.read(cx).settings.read(cx).page();
        if menu == Menu::Settings && page == SettingsPage::History {
            self.measure_clearing(self.settings_model.clearing, window, cx);
        }
        self.hear_the_opening(early, window, cx);
    }

    fn hear_the_opening(
        &mut self,
        mut notices: Vec<Notice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = self.backend.app.settings();
        let is_newer = settings
            .trouble()
            .is_some_and(|trouble| trouble.is_newer_format());
        let is_remembered = is_newer || settings.is_written();
        if !is_remembered {
            notices.retain(|notice| !matches!(notice, Notice::Trouble(SessionError::App(_))));
            self.toast(Toast::Problem(Msg::ToastNotRemembered), cx);
        }
        self.hear(notices, window, cx);
    }

    pub(crate) fn in_background<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&WorkspaceSession) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(open) = &self.open else {
            return;
        };
        let session = open.session.clone();
        let asked = session.clone();
        let branch = open.branch.clone();
        let working = cx.background_spawn(async move { session.pressed_on(&branch, work) });
        cx.spawn_in(window, async move |desk, cx| {
            let done = working.await;
            let _ = desk.update_in(cx, |desk, window, cx| {
                let is_same = desk
                    .open
                    .as_ref()
                    .is_some_and(|open| Arc::ptr_eq(&open.session, &asked));
                if is_same {
                    then(desk, done, window, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn flush(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.needs_flush = true;
        if open.flushing {
            return;
        }
        open.flushing = true;
        open.needs_flush = false;
        self.in_background(
            window,
            cx,
            |session| session.flush(),
            |desk, _, window, cx| {
                if let Some(open) = &mut desk.open {
                    open.flushing = false;
                    if open.needs_flush {
                        desk.flush(window, cx);
                    }
                }
            },
        );
    }

    pub(crate) fn complain(&self, error: &SessionError, cx: &mut Context<Self>) {
        self.toast(Toast::Problem(trouble::words(error, None)), cx);
    }

    pub(crate) fn opened_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        match menu {
            Menu::History => self.load_history(window, cx),
            Menu::Settings => self.measure_history(window, cx),
            Menu::Git => self.read_changes(window, cx),
            Menu::Request
            | Menu::Flows
            | Menu::Nfts
            | Menu::LoadTest
            | Menu::Environment
            | Menu::Mcp => {}
        }
    }

    fn tell_exposed(&mut self, files: &[ExposedFile], cx: &mut Context<Self>) {
        self.stop_telling_exposed(cx);
        let exposed = trouble::of_exposed_files(files);
        let message = exposed.as_ref().map(trouble::tell);
        if let Some(open) = &mut self.open {
            open.environment.exposed = exposed;
        }
        let is_on_screen = self.shell.read(cx).is_at(Menu::Environment);
        if let Some(message) = message.filter(|_| !is_on_screen) {
            self.toast(Toast::Problem(message), cx);
        }
    }

    pub(crate) fn stop_telling_exposed(&self, cx: &mut Context<Self>) {
        let is_about = |told: &Msg| {
            matches!(
                told,
                Msg::LeakFoundTracked { .. } | Msg::LeakFoundOpen { .. }
            )
        };
        self.withdraw(is_about, cx);
    }

    pub(crate) fn name_of(&self, document: &DocPath) -> String {
        let session = self.open.as_ref().map(|open| &open.session);
        if let Some(group) = session.and_then(|session| session.group(document)) {
            return group.name;
        }
        let name = match &self.open {
            Some(open) => open.environment.title(document),
            None => document_name(document),
        };
        name.to_string()
    }

    fn hear(&mut self, notices: Vec<Notice>, window: &mut Window, cx: &mut Context<Self>) {
        let (mut documents, mut branches, mut history, mut changes) = (false, false, false, false);
        let files = notices.iter().any(may_change_which_files_are_there);
        for notice in notices {
            match notice {
                Notice::DocumentsChanged(_)
                | Notice::DraftChanged(_)
                | Notice::DraftConflicts(_)
                | Notice::DraftHasTextWithoutAPlace(_)
                | Notice::EnvironmentSwitched(_)
                | Notice::TabsChanged => documents = true,
                Notice::DraftOfAnotherWindowKept { document, file } => {
                    documents = true;
                    let name = self.name_of(&document);
                    self.toast(Toast::Problem(Msg::ToastDraftKept { name, file }), cx);
                }
                Notice::DraftFromBeforeGitKept { document, file } => {
                    documents = true;
                    let name = self.name_of(&document);
                    let message = Msg::ToastDraftBeforeGitKept { name, file };
                    self.toast(Toast::Problem(message), cx);
                }
                Notice::SourcesChanged => {
                    documents = true;
                    if let Some(open) = &mut self.open {
                        open.environment.forget_what_was_done();
                    }
                }
                Notice::BranchSwitched {
                    to,
                    kept_drafts,
                    restored_drafts,
                    ..
                } => {
                    let branch = branch_name(&to, cx).to_string();
                    let count = |drafts: usize| digits(drafts as u64);
                    let message = match (restored_drafts, kept_drafts) {
                        (0, 0) => Msg::ToastBranchSwitched { branch },
                        (0, kept) => Msg::ToastKeptDrafts {
                            branch,
                            count: count(kept),
                        },
                        (restored, _) => Msg::ToastRestoredDrafts {
                            branch,
                            count: count(restored),
                        },
                    };
                    self.toast(Toast::Done(message), cx);
                    if let Some(open) = &mut self.open {
                        open.git.follow(&to);
                    }
                    self.follow_branch(to, window, cx);
                    self.show_git(window, cx);
                    (documents, branches, changes) = (true, true, true);
                }
                Notice::BranchFollowed(to) => {
                    if let Some(open) = &mut self.open {
                        open.git.follow(&to);
                        open.request.follow_the_runs(&open.branch, &to);
                        open.branch = to;
                    }
                    self.show_history_model(window, cx);
                    self.show_git(window, cx);
                    (documents, branches, changes) = (true, true, true);
                }
                Notice::BranchesChanged => (branches, changes) = (true, true),
                Notice::WorktreeChanged => changes = true,
                Notice::HistoryAdded => {
                    history = true;
                    self.history_leaks(None, window, cx);
                }
                Notice::FilesExposed(files) => {
                    self.tell_exposed(&files, cx);
                    self.show_environments(window, cx);
                }
                Notice::HistoryWaiting(waiting) => self.history_waits(waiting, window, cx),
                Notice::Trouble(error) => {
                    if let Some(newer) = trouble::newer_draft(&error)
                        && newer.document.kind() == DocKind::Environment
                    {
                        if let Some(open) = &mut self.open {
                            open.environment.newer_draft(newer);
                        }
                        documents = true;
                        continue;
                    }
                    let leak = trouble::leak_of_the_history(&error);
                    let is_on_screen =
                        leak.is_some() && self.shell.read(cx).menu() == Menu::History;
                    if leak.is_some() {
                        self.history_leaks(leak, window, cx);
                    }
                    if !is_on_screen {
                        self.complain(&error, cx);
                    }
                }
            }
        }
        if documents {
            self.refresh_environment(window, cx);
        }
        let request = self.open.as_mut().map(|open| &mut open.request);
        let looks_again = files && request.is_some_and(RequestDesk::must_look_for_files_again);
        if documents || looks_again {
            self.show_requests(window, cx);
        }
        if branches {
            self.load_branches(window, cx);
        }
        if history {
            self.history_changed(window, cx);
        }
        if changes {
            self.read_changes(window, cx);
        }
    }
}
