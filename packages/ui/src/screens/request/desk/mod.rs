mod auth;
mod card;
mod certificates;
mod editing;
mod files;
mod graphql_schema;
mod guarded;
mod hosts;
mod on_disk;
mod reopening;
mod saving;
mod secrets;
mod sending;
mod tree;
mod visual;

use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::{Context, SharedString, Window};
use pirap_application::ports::{PackageRefusal, ScriptFault, Sender};
use pirap_application::session::HeaderSetAt;
use pirap_application::session::{
    AroundGroup, AroundRequest, Conflict, DocumentView, SessionError, TreeError, WorkspaceSession,
    attached_to,
};
use pirap_application::{SendProblem, WhyStopped};
use pirap_components::Toast;
use pirap_domain::request::{Request, RequestSettings};
use pirap_domain::{
    Actor, BranchKey, DocPath, Group, PackageChecksum, PackageId, RedactedText, TabMenu,
};
use pirap_text::Msg;

use crate::desk::{Desk, trouble};
use crate::screens::environment::desk::variable_row;
use crate::screens::request::group::folder_in_the_workspace;
use crate::screens::request::model::{
    ChangedField, GroupChoice, GroupPage, Page, Question, RequestCommand, RequestModel,
    RequestNotice, SavedAs, StoppedBy, ToFix,
};
use crate::screens::request::outcome::Reply;
use crate::screens::request::sidebar::example_words;
use card::AskedAbout;
use hosts::{HostQuestions, Shown};
use saving::{Guarding, Saving, Waiting};
use sending::{About, Sends, Work};

const PACKAGE_LOCK: &str = "pirap/packages.lock.yaml";

static TIMES: AtomicU64 = AtomicU64::new(1);

fn number_of_this_time() -> u64 {
    TIMES.fetch_add(1, Ordering::Relaxed)
}

#[derive(Default)]
pub(crate) struct RequestDesk {
    asked: Option<Asked>,
    waiting: Option<Waiting>,
    saved: Option<(DocPath, SavedAs)>,
    to_fix: Option<(DocPath, ToFix)>,
    sends: Sends,
    tokens: Sends,
    tree: tree::TreeDesk,
    held: HostQuestions,
    schemas: Sends,
    visuals: visual::Visuals,
    card: Option<AskedAbout>,
    cards_opened: u64,
    is_making_an_example: bool,
    files: certificates::FilesOfRows,
    disk: on_disk::OnDisk,
    reopened: reopening::ReopenedTabs,
}

enum Asked {
    Across(Box<tree::Across>),
    Close(DocPath),
    Discard(DocPath),
    SaveTo {
        path: DocPath,
        closes: bool,
    },
    Guard(Guarding),
    HeaderSetName {
        path: DocPath,
        of: Option<HeaderSetAt>,
    },
    DeleteHeaderSet {
        path: DocPath,
        set: HeaderSetAt,
    },
    Changes {
        path: DocPath,
        rows: Vec<ChangedField>,
    },
    DeleteFromTree(DocPath),
}

impl Asked {
    fn path(&self) -> &DocPath {
        match self {
            Self::Close(path)
            | Self::Discard(path)
            | Self::DeleteFromTree(path)
            | Self::SaveTo { path, .. }
            | Self::Changes { path, .. }
            | Self::HeaderSetName { path, .. }
            | Self::DeleteHeaderSet { path, .. } => path,
            Self::Guard(guarding) => guarding.path(),
            Self::Across(across) => across.change.item(),
        }
    }
}

fn group_choices(session: &WorkspaceSession) -> Vec<GroupChoice> {
    let groups = session.request_groups().into_iter();
    groups
        .map(|group| GroupChoice {
            inside: session.titles_above(&group.path).join(" / ").into(),
            path: group.path,
            title: group.name.into(),
        })
        .collect()
}

fn group_page(
    session: &WorkspaceSession,
    view: &DocumentView,
    files: &certificates::FilesOfRows,
) -> Option<GroupPage> {
    let path = &view.summary.path;
    let group = session.group(path)?;
    let edited = session.changed_variables(path);
    let rows = view.rows.iter();
    Some(GroupPage {
        group,
        around: session.around_group(path)?,
        secrets: session.secrets_of_a_collection(path),
        certificate_files: files.of(path),
        rows: rows.map(|row| variable_row(row, &edited)).collect(),
        as_text: session.variables_as_text(path),
    })
}

fn request_that_stands_in_for(group: &Group) -> Request {
    Request {
        headers: group.headers.clone(),
        auth: group.auth.clone(),
        scripts: group.scripts.clone(),
        docs: group.docs.clone(),
        settings: RequestSettings {
            proxy: group.proxy.clone(),
            ..RequestSettings::default()
        },
        ..Request::default()
    }
}

fn surroundings_that_stand_in_for(around: &AroundGroup) -> AroundRequest {
    AroundRequest {
        names: around.names.clone(),
        auth_above: around.auth_above.clone(),
        environment: around.environment.clone(),
        ..AroundRequest::default()
    }
}

impl RequestDesk {
    pub fn leave_the_branch(&mut self) {
        self.asked = None;
        self.waiting = None;
        self.saved = None;
        self.to_fix = None;
        self.visuals.leave();
        self.tree = tree::TreeDesk::default();
        self.files.look_again();
    }

    pub fn must_look_for_files_again(&mut self) -> bool {
        self.files.look_again()
    }

    fn model(
        &self,
        session: &WorkspaceSession,
        branch: &BranchKey,
        sender: &dyn Sender,
    ) -> RequestModel {
        let menu = session.request_menu();
        let active = menu.active.as_ref();
        let item = active.and_then(|path| menu.tabs.iter().find(|tab| tab.path == *path));
        let page = item.and_then(|item| {
            let titles = session.titles_above(&item.path).into_iter();
            let view = session.document(&item.path)?;
            let group = group_page(session, &view, &self.files);
            let (request, mut around) = match &group {
                Some(page) => (
                    request_that_stands_in_for(&page.group),
                    surroundings_that_stand_in_for(&page.around),
                ),
                None => (
                    session.request(&item.path).unwrap_or_default(),
                    (session.around_request(sender, &item.path)).unwrap_or_default(),
                ),
            };
            let key = (branch.clone(), item.path.clone());
            if let Some(host) = self.sends.host(&key) {
                around.host.clone_from(host);
            }
            let reply = self.sends.reply(&key);
            Some(Page {
                place: Some(view.place),
                token: self.token(session, &key, &request, &around),
                unready_files: self.disk.unready(attached_to(&request.body)),
                request,
                around,
                secrets: session.secret_fields(&item.path),
                drawn: self.visuals.drawn(&item.path, &reply),
                is_in_the_lock: self.disk.is_in_the_lock(&reply),
                reply,
                downloading: self.sends.downloading(&key),
                schema_load: self.schemas.reply(&key),
                groups: titles.map(SharedString::from).collect(),
                broken: item.problem.as_ref().map(trouble::of_a_file),
                item: item.clone(),
                group: group.map(Box::new),
            })
        });
        RequestModel {
            notice: page.as_ref().and_then(|page| self.notice(page, branch)),
            question: self
                .question(session)
                .or_else(|| self.question_of_a_send(session, branch))
                .or_else(|| self.visuals.question(session, page.as_ref()?)),
            page: page.map(|mut page| {
                let can_be_read = page.broken.is_none() || page.item.draft.is_some();
                page.broken = page.broken.filter(|_| !can_be_read);
                page
            }),
            from_tree: self.tree.notes(session),
            menu,
        }
    }

    fn question_of_a_send(
        &self,
        session: &WorkspaceSession,
        branch: &BranchKey,
    ) -> Option<Question> {
        let (question, path, about) = self.first_question(session, branch)?;
        let name = SharedString::from(session.request_item(path)?.name);
        let path = path.clone();
        Some(match about {
            About::Hosts(deliveries) => Question::NewHost {
                question,
                leaving: hosts::leaving(session, &path, deliveries),
                path,
                name,
            },
            About::Packages(asked) => Question::Packages {
                question,
                path,
                asked: asked.clone(),
            },
            About::Vault(asked) => Question::Vault {
                question,
                path,
                asked: asked.clone(),
            },
        })
    }

    fn notice(&self, page: &Page, branch: &BranchKey) -> Option<RequestNotice> {
        let draft = page.item.draft.as_ref();
        match draft.and_then(|draft| draft.conflict) {
            _ if draft.is_some() && page.broken.is_some() => Some(RequestNotice::BrokenOutside),
            Some(Conflict::ChangedElsewhere) => Some(RequestNotice::ChangedOutside),
            Some(Conflict::DeletedElsewhere) => Some(RequestNotice::DeletedOutside),
            None if draft.is_some() => {
                let to_fix = self.to_fix.as_ref();
                let to_fix = to_fix.filter(|(path, _)| *path == page.item.path);
                let to_fix = to_fix.map(|(_, to_fix)| RequestNotice::ToFix(to_fix.clone()));
                to_fix.or_else(|| {
                    let key = (branch.clone(), page.item.path.clone());
                    self.reopened.line(&key).map(RequestNotice::Reopened)
                })
            }
            None => {
                let saved = self.saved.as_ref();
                let saved = saved.filter(|(path, _)| *path == page.item.path);
                saved.map(|(_, saved)| RequestNotice::Saved(saved.clone()))
            }
        }
    }

    fn question(&self, session: &WorkspaceSession) -> Option<Question> {
        let asked = self.asked.as_ref()?;
        if let Asked::DeleteFromTree(path) = asked {
            return tree::question_of_a_deletion(session, path);
        }
        if let Asked::Across(across) = asked {
            return tree::question_of_a_change(session, across);
        }
        let item = session.request_item(asked.path())?;
        let name = SharedString::from(item.name);
        Some(match asked {
            Asked::DeleteFromTree(_) | Asked::Across(_) => return None,
            Asked::Close(path) => Question::Close {
                path: path.clone(),
                name,
            },
            Asked::Discard(path) => Question::Discard {
                path: path.clone(),
                name,
                is_unsaved: path.is_unsaved(),
            },
            Asked::SaveTo { path, .. } => {
                let groups = group_choices(session);
                let key = (session.current_branch(), path.clone());
                let home = self.reopened.home_among(&groups, &key);
                Question::SaveTo {
                    path: path.clone(),
                    name,
                    first: home.or(groups.first()).map(|group| group.path.clone()),
                    groups,
                }
            }
            Asked::Guard(guarding) => Question::Guard(guarding.model(session)),
            Asked::HeaderSetName { path, of } => Question::HeaderSetName {
                path: path.clone(),
                of: of.clone(),
            },
            Asked::DeleteHeaderSet { path, set } => Question::DeleteHeaderSet {
                path: path.clone(),
                set: set.clone(),
            },
            Asked::Changes { rows, .. } => Question::Changes {
                name,
                rows: rows.clone(),
            },
        })
    }
}

impl Desk {
    fn session(&self) -> Option<&WorkspaceSession> {
        self.open.as_ref().map(|open| &*open.session)
    }

    pub(crate) fn show_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.backend.clock.now();
        let may_ask = self.may_ask_about_a_page(cx);
        let Some(open) = &mut self.open else {
            return;
        };
        let sender = &*self.backend.sending.sender;
        let requests = &mut open.request;
        let screen = self.shell.read(cx).request.clone();
        for moved in open.session.take_the_moves() {
            requests.follow_the_move(&moved);
            if moved.branch == open.branch {
                screen.update(cx, |screen, _| screen.follow_the_move(&moved));
            }
        }
        screen.update(cx, |screen, _| {
            screen.take_the_variables_along(&open.session)
        });
        requests.forget_deleted_requests(&open.session, &open.branch);
        (requests.reopened).forget_the_gone(&open.session, &open.branch);
        if open.session.current_branch() == open.branch {
            let is_there = |path: &DocPath| open.session.request_item(path).is_some();
            screen.update(cx, |screen, _| {
                screen.set_aside_the_texts_of_the_gone(&open.branch, is_there);
            });
        }
        let is_over = matches!(
            &requests.asked,
            Some(Asked::Guard(guarding)) if guarding.is_over(&open.session)
        );
        if is_over || requests.question(&open.session).is_none() {
            requests.asked = None;
        }
        let mut model = open.request.model(&open.session, &open.branch, sender);
        open.request.visuals.keep_those_of(&model.menu);
        let waiting = (model.question)
            .take_if(|question| matches!(question, Question::PageHost { .. }) && !may_ask);
        let shown = match &model.question {
            Some(
                Question::NewHost { question, .. }
                | Question::Vault { question, .. }
                | Question::Packages { question, .. },
            ) => Shown::TheSend(*question),
            Some(Question::PageHost { question, .. }) => Shown::ThePage(*question),
            Some(Question::Guard(_)) => Shown::TheSaveGuard,
            Some(_) => Shown::AnotherQuestion,
            None => Shown::Nothing,
        };
        let rows = certificates::rows_shown(&model);
        let on_disk = on_disk::Wanted::by(&model);
        open.request.held.show(shown, now);
        let branches = self.shell.read(cx).branches.clone();
        if matches!(model.question, Some(Question::Guard(_))) {
            self.withdraw(|message| matches!(message, Msg::ToastSaveWaits { .. }), cx);
        }
        if model.question.is_some() {
            branches.update(cx, |branches, cx| branches.close(window, cx));
        }
        self.wait_for_room(waiting.is_some(), window, cx);
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
        self.show_the_card(window, cx);
        self.look_for_certificate_files(rows, window, cx);
        self.look_at_the_disk(on_disk, window, cx);
        self.ask_what_waited(window, cx);
    }

    fn ask_about_request(
        &mut self,
        asked: Option<Asked>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &mut self.open {
            open.request.asked = asked;
        }
        self.show_requests(window, cx);
    }

    fn change_requests(
        &mut self,
        change: impl FnOnce(&WorkspaceSession),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(session) = self.session() {
            change(session);
        }
        self.show_requests(window, cx);
        self.flush(window, cx);
    }

    fn complain_about_the_tree(&self, error: TreeError, cx: &mut Context<Self>) {
        let error = match error {
            TreeError::Session(error) => error,
            TreeError::NameTaken => SessionError::TitleTaken,
            TreeError::NotInTheTree(path) | TreeError::AddedSince(path) => {
                SessionError::NotOpen(path)
            }
            TreeError::IntoItself => return self.toast(Toast::Problem(Msg::TreeIntoItself), cx),
            TreeError::OutsideACollection => {
                return self.toast(Toast::Problem(Msg::TreeOutsideCollection), cx);
            }
            TreeError::CollectionInsideAnother => {
                return self.toast(Toast::Problem(Msg::TreeCollectionInside), cx);
            }
            TreeError::TooManyVariables => {
                return self.toast(Toast::Problem(Msg::TreeTooManyVariables), cx);
            }
            TreeError::UsedSince(name) => {
                let name = name.as_str().to_owned();
                return self.toast(Toast::Problem(Msg::TreeUsedSince { name }), cx);
            }
            TreeError::MayNotCreate => SessionError::NotOpen(DocPath::workspace()),
        };
        self.complain(&error, cx);
    }

    pub(crate) fn obey_request(
        &mut self,
        command: RequestCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.may_go_on(&command, window, cx) {
            return;
        }
        match command {
            RequestCommand::Tree(command) => self.obey_tree(command, window, cx),
            RequestCommand::Card(command) => self.obey_card(command, window, cx),
            RequestCommand::KeepTyped => {}
            RequestCommand::Create => {
                let create = |session: &WorkspaceSession| {
                    session.start_request();
                };
                self.change_requests(create, window, cx);
            }
            RequestCommand::Reopen(entry) => self.reopen_request(entry, window, cx),
            RequestCommand::CloseReopenedLine(path) => {
                self.close_the_reopened_line(&path, window, cx);
            }
            RequestCommand::CreateExample => {
                let Some(open) = &mut self.open else {
                    return;
                };
                if std::mem::replace(&mut open.request.is_making_an_example, true) {
                    return;
                }
                let words = example_words(cx);
                self.in_background(
                    window,
                    cx,
                    move |session| {
                        let made = session.create_example_collection(&words, &Actor::User)?;
                        let mut tree = session.tree().into_iter();
                        let item = tree.find(|item| item.path == made);
                        Ok(item.map(|item| item.name).unwrap_or_default())
                    },
                    |desk, made, window, cx| {
                        if let Some(open) = &mut desk.open {
                            open.request.is_making_an_example = false;
                        }
                        match made {
                            Ok(name) => desk.toast(Toast::Done(Msg::ExampleCreated { name }), cx),
                            Err(error) => desk.complain_about_the_tree(error, cx),
                        }
                        desk.show_requests(window, cx);
                    },
                );
            }
            RequestCommand::Show(path) => {
                let show = |session: &WorkspaceSession| {
                    session.preview_tab(TabMenu::Request, &path);
                };
                self.change_requests(show, window, cx);
            }
            RequestCommand::Keep(path) => {
                let keep = |session: &WorkspaceSession| {
                    session.open_tab(TabMenu::Request, &path);
                };
                self.change_requests(keep, window, cx);
            }
            RequestCommand::OpenGroup { path, is_open } => {
                let open = |session: &WorkspaceSession| session.set_folder_open(&path, is_open);
                self.change_requests(open, window, cx);
            }
            RequestCommand::Edit { place, change } => {
                self.edit_request(&place, change, window, cx);
            }
            RequestCommand::Close(path) => self.close_request(path, window, cx),
            RequestCommand::CloseAnyway { path, keeps_draft } => {
                self.forget_what_waits(&path, cx);
                self.ask_about_request(None, window, cx);
                self.close_the_tab(&path, !keeps_draft, window, cx);
            }
            RequestCommand::SaveAndClose(path) => self.save_request(path, true, window, cx),
            RequestCommand::Save(path) => self.save_request(path, false, window, cx),
            RequestCommand::SaveTo { path, into, name } => {
                self.save_request_to(path, into, name, window, cx);
            }
            RequestCommand::AnswerGuard { path, answer } => {
                self.answer_request_guard(&path, &answer, window, cx);
            }
            RequestCommand::AskToDiscard(path) => {
                self.ask_about_request(Some(Asked::Discard(path)), window, cx);
            }
            RequestCommand::Discard(path) | RequestCommand::UseFile(path) => {
                self.forget_what_waits(&path, cx);
                if let Some(open) = &mut self.open {
                    open.request.to_fix = None;
                    open.request.saved = None;
                }
                self.ask_about_request(None, window, cx);
                self.discard_request(path, window, cx);
            }
            RequestCommand::ShowChanges(path) => self.show_request_changes(path, window, cx),
            RequestCommand::UseDraft(path) => {
                self.change_requests(|session| session.keep_mine(&path), window, cx);
            }
            RequestCommand::Send(path) => self.send_request(path, window, cx),
            RequestCommand::Stop { path, by } => self.stop_run(Work::Send, &path, by, window, cx),
            RequestCommand::StopAsking { path, by } => self.stop_the_asking(&path, by, window, cx),
            RequestCommand::Secret(command) => self.obey_secret(command, window, cx),
            RequestCommand::Token(command) => self.obey_token(command, window, cx),
            RequestCommand::LoadSchema(path) => self.load_schema(path, window, cx),
            RequestCommand::StopSchema(path) => {
                self.stop_run(Work::LoadSchema, &path, StoppedBy::TheButton, window, cx);
            }
            RequestCommand::OpenPackageLock => {
                if let Some(open) = &self.open {
                    let root = open.session.root().as_path();
                    cx.open_with_system(&root.join(PACKAGE_LOCK));
                }
            }
            RequestCommand::AnswerVault {
                question,
                is_agreed,
            }
            | RequestCommand::AnswerPackages {
                question,
                is_agreed,
            }
            | RequestCommand::AnswerNewHost {
                question,
                is_agreed,
            } => {
                self.answer_the_send(question, is_agreed, window, cx);
            }
            RequestCommand::SayAnswerNotSaved(file) => {
                let path = file.display().to_string();
                self.toast(Toast::Problem(Msg::AnswerNotSaved { path }), cx);
            }
            RequestCommand::SaveAnswer { got, file } => {
                self.save_answer_body(got, file, window, cx);
            }
            RequestCommand::ChooseFile {
                place,
                wanted,
                file,
            } => self.choose_request_file(place, wanted, file, window, cx),
            RequestCommand::OpenLink(link) => self.open_page(link, cx),
            RequestCommand::LookAtThePage(path) => self.look_at_the_page(&path, window, cx),
            RequestCommand::LookAwayFromThePage(path) => {
                self.look_away_from_the_page(&path, window, cx);
            }
            RequestCommand::AnswerPageHost {
                question,
                is_agreed,
            } => self.answer_about_a_host(question, is_agreed, window, cx),
            RequestCommand::ChoosePageHostsAgain(path) => {
                self.choose_the_hosts_again(&path, window, cx);
            }
            RequestCommand::StopPageHosts(path) => self.stop_the_hosts(&path, window, cx),
            RequestCommand::OpenEnvironment => self.open_the_environment(window, cx),
            RequestCommand::ShowInFinder(path) => {
                if let Some(session) = self.session() {
                    let root = session.root().as_path();
                    cx.reveal_path(&root.join(folder_in_the_workspace(&path)));
                }
            }
            RequestCommand::Certificate { path, change } => {
                self.change_certificates(&path, change, window, cx);
            }
            RequestCommand::LeaveQuestion => self.ask_about_request(None, window, cx),
            RequestCommand::AskHeaderSetName { path, of } => {
                self.ask_about_request(Some(Asked::HeaderSetName { path, of }), window, cx);
            }
            RequestCommand::AskToDeleteHeaderSet { path, set } => {
                let asked = Asked::DeleteHeaderSet { path, set };
                self.ask_about_request(Some(asked), window, cx);
            }
            RequestCommand::ChangeHeaderSets { path, change } => {
                self.ask_about_request(None, window, cx);
                self.save_with_answers(Saving::of_header_sets(path, change), window, cx);
            }
        }
    }

    fn may_go_on(
        &mut self,
        command: &RequestCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(
            command,
            RequestCommand::Edit { .. } | RequestCommand::Card(_)
        ) {
            return true;
        }
        if self.keep_the_last_edit_of_a_group(cx) {
            self.show_requests(window, cx);
            self.flush(window, cx);
        }
        let (RequestCommand::Save(path) | RequestCommand::SaveAndClose(path)) = command else {
            return true;
        };
        let screen = self.shell.read(cx).request.clone();
        if !screen.read(cx).has_unfinished_variables_of(path, cx) {
            return true;
        }
        self.ask_about_request(None, window, cx);
        screen.update(cx, |screen, cx| {
            screen.show_the_unfinished_variable(window, cx);
        });
        false
    }

    fn close_request(&mut self, path: DocPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.session() else {
            return;
        };
        let has_draft = |path| {
            let item = session.request_item(path);
            item.is_some_and(|item| item.draft.is_some())
        };
        let is_untouched =
            path.is_unsaved() && session.request(&path).as_ref() == Some(&Request::default());
        if has_draft(&path) && !is_untouched {
            self.ask_about_request(Some(Asked::Close(path)), window, cx);
        } else {
            self.close_the_tab(&path, is_untouched, window, cx);
        }
    }

    fn close_the_tab(
        &mut self,
        path: &DocPath,
        drops_draft: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.forget_the_send(path);
        self.change_requests(
            |session| session.close_tab(TabMenu::Request, path),
            window,
            cx,
        );
        if drops_draft {
            self.discard_request(path.clone(), window, cx);
        }
    }

    fn discard_request(&mut self, path: DocPath, window: &mut Window, cx: &mut Context<Self>) {
        if path.is_unsaved() {
            self.forget_the_send(&path);
        }
        let screen = self.shell.read(cx).request.clone();
        screen.update(cx, |screen, _| screen.give_up_the_text_of(&path));
        self.in_background(
            window,
            cx,
            move |session| session.discard_draft(&path, &Actor::User),
            |desk, discarded, window, cx| {
                if let Err(error) = discarded {
                    desk.complain(&error, cx);
                }
                desk.show_requests(window, cx);
            },
        );
    }

    fn show_request_changes(&mut self, path: DocPath, window: &mut Window, cx: &mut Context<Self>) {
        let asked = path.clone();
        let typed = self.typed_so_far(cx);
        self.in_background(
            window,
            cx,
            move |session| session.draft_differences(&asked),
            move |desk, changes, window, cx| {
                let text = |text: Option<RedactedText>| {
                    let text = text.map(|text| text.to_string());
                    SharedString::from(text.unwrap_or_default())
                };
                let rows = changes.into_iter().map(|change| ChangedField {
                    field: change.field.to_string().into(),
                    from: text(change.from),
                    to: text(change.to),
                });
                let rows = rows.collect();
                desk.ask_late(Asked::Changes { path, rows }, typed, window, cx);
            },
        );
    }

    pub(crate) fn tell_not_saved(
        &self,
        error: &pirap_application::session::SessionError,
        path: &DocPath,
        cx: &mut Context<Self>,
    ) {
        self.toast(Toast::Problem(trouble::words(error, Some(path))), cx);
    }

    pub(crate) fn save_request(
        &mut self,
        path: DocPath,
        closes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if path.is_unsaved() {
            self.ask_about_request(Some(Asked::SaveTo { path, closes }), window, cx);
        } else {
            self.forget_what_waits(&path, cx);
            self.ask_about_request(None, window, cx);
            self.save_with_answers(Saving::of(path, closes), window, cx);
        }
    }
}

fn promised_checksum(reply: &Reply) -> Option<(PackageId, PackageChecksum)> {
    let Reply::Failed(SendProblem::ScriptStopped(stopped)) = reply else {
        return None;
    };
    let WhyStopped::Failed(error) = &stopped.why else {
        return None;
    };
    let ScriptFault::Package(refusal) = &error.fault else {
        return None;
    };
    match &**refusal {
        PackageRefusal::ChecksumDiffers { package, saved, .. } => {
            Some((package.clone(), saved.clone()))
        }
        _ => None,
    }
}
