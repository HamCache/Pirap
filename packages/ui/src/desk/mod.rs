pub mod pages;
pub(crate) mod running;
pub(crate) mod session;
pub(crate) mod sight;
pub(crate) mod tables;
pub(crate) mod trouble;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    AppContext as _, Context, Entity, SharedString, Subscription, Task, Window, WindowAppearance,
};
use pirap_application::SettingChange;
use pirap_application::app_usage::AppUsage;
use pirap_application::ports::{BrowserOpener, Clock, EditorError, SecretClipboard, UsageReader};
use pirap_components::Toast;
use pirap_domain::{DocPath, Settings, SidebarWidth, Theme, WindowPlace, WorkspaceRoot};
use pirap_text::{Language, Moment, Msg, speak, without_word_ends};
use pirap_themes::{Scheme, wear};

use crate::actions::set_menu_bar;
use crate::screens::choose::model::{Chooser, Recent, Trouble, TroubleReason};
use crate::screens::leaving::desk::{Arrival, Departure, Leave, Quitting};
use crate::screens::request::DrawSvg;
use crate::screens::request::model::RequestCommand;
use crate::screens::settings::model::SettingsModel;
use crate::shared::{Command, Outbox, home_path};
use crate::shell::Shell;
use pages::PageViews;
use running::GitRuns;
use session::Open;
use sight::Sight;

const RESULTS_SHOWN: usize = 50;

#[derive(Clone)]
pub struct Backend {
    pub app: Arc<pirap_application::App>,
    pub clock: Arc<dyn Clock>,
    pub clipboard: Arc<dyn SecretClipboard>,
    pub browser: Arc<dyn BrowserOpener>,
    pub usage: Arc<dyn UsageReader>,
    pub sending: pirap_application::SendPorts,
    pub pages: Rc<dyn PageViews>,
    pub draw_svg: DrawSvg,
    pub settings_file: PathBuf,
    pub licences: Option<PathBuf>,
    pub version: SharedString,
}

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const TIME_TO_END_GIT: Duration = Duration::from_secs(60);
const TIME_TO_END_SENDS: Duration = Duration::from_secs(1);

pub struct Desk {
    pub shell: Entity<Shell>,
    pub(crate) backend: Backend,
    pub(crate) settings_model: SettingsModel,
    pub(crate) chooser: Chooser,
    pub(crate) open: Option<Open>,
    pub(crate) is_dirty: bool,
    pub(crate) saving: Option<Task<()>>,
    looking: Option<Task<()>>,
    looking_at_recent: Option<Task<()>>,
    pub(crate) choice: u64,
    pub(crate) leave: Option<Leave>,
    pub(crate) departure: Departure,
    pub(crate) quitting: Option<Quitting>,
    pub(crate) git_runs: GitRuns,
    _requests: Subscription,
    _appearance: Subscription,
    _activation: Subscription,
}

impl Desk {
    pub fn new(backend: Backend, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = backend.app.settings().current();
        let outbox = Outbox::new(cx);
        speak(Language::of(&settings.language), cx);
        wear(
            Scheme::of(settings.theme, window.appearance()),
            settings.theme,
            cx,
        );
        set_menu_bar(&settings, cx);
        let version = backend.version.clone();
        let shell = cx.new(|cx| Shell::new(outbox.clone(), version, &settings, window, cx));
        let requests =
            cx.subscribe_in(outbox.requests(), window, |desk, _, command, window, cx| {
                desk.obey(command.clone(), window, cx);
            });
        let appearance = cx.observe_window_appearance(window, |desk, window, cx| {
            if desk.settings().theme == Theme::System {
                desk.wear(window.appearance(), cx);
            }
        });
        let activation = cx.observe_window_activation(window, |desk, window, cx| {
            if window.is_window_active() {
                desk.look_again(window, cx);
            }
        });
        let desk = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let may_leave = desk.update(cx, |desk, cx| desk.may_leave_the_app(window, cx));
            may_leave.unwrap_or(true)
        });
        let usage = AppUsage::new(backend.clock.clone(), backend.usage.clone());
        let dev_tools = shell.read(cx).dev_tools.clone();
        dev_tools.update(cx, |tools, _| tools.measure_with(usage));
        let pages = backend.pages.clone();
        let requests_on_screen = shell.read(cx).request.clone();
        let draw_svg = backend.draw_svg.clone();
        requests_on_screen.update(cx, |screen, _| {
            screen.show_pages_with(pages);
            screen.draw_svg_with(draw_svg.clone());
        });
        let history = shell.read(cx).history.clone();
        history.update(cx, |screen, _| screen.draw_svg_with(draw_svg));
        let settings_model = SettingsModel {
            file: backend.settings_file.clone(),
            licences: backend.licences.clone(),
            version: backend.version.clone(),
            ..SettingsModel::default()
        };
        let mut desk = Self {
            shell,
            backend,
            settings_model,
            chooser: Chooser::default(),
            open: None,
            is_dirty: false,
            saving: None,
            looking: None,
            looking_at_recent: None,
            choice: 0,
            leave: None,
            departure: Departure::default(),
            quitting: None,
            git_runs: GitRuns::default(),
            _requests: requests,
            _appearance: appearance,
            _activation: activation,
        };
        desk.show_chooser(cx);
        desk.show_settings(window, cx);
        desk.list_recent(cx);
        desk
    }

    pub fn settings(&self) -> Settings {
        self.backend.app.settings().current()
    }

    fn look_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_model.broken.is_some() {
            self.read_settings_again(window, cx);
        }
        self.read_import_again(window, cx);
        if self.shell.read(cx).is_choosing() {
            self.list_recent(cx);
        }
    }

    pub(crate) fn list_recent(&mut self, cx: &mut Context<Self>) {
        self.chooser.recent = self.recent(cx);
        self.refresh_chooser(cx);
        self.look_at_recent(cx);
    }

    pub(crate) fn recent(&self, cx: &gpui_kit::App) -> Vec<Recent> {
        let now = Moment::new(self.backend.clock.now(), cx);
        self.settings()
            .recent_workspaces
            .into_iter()
            .map(|recent| Recent {
                branch: self
                    .chooser
                    .recent
                    .iter()
                    .find(|known| known.root == recent.root)
                    .and_then(|known| known.branch.clone()),
                opened: Moment::new(recent.opened_at, cx).day_age(&now),
                root: recent.root,
            })
            .collect()
    }

    fn look_at_recent(&mut self, cx: &mut Context<Self>) {
        let app = self.backend.app.clone();
        let roots: Vec<WorkspaceRoot> = self
            .chooser
            .recent
            .iter()
            .map(|recent| recent.root.clone())
            .collect();
        let looking = cx.background_spawn(async move {
            roots
                .into_iter()
                .filter_map(|root| app.inspect(&root).ok())
                .map(|inspection| (inspection.root, inspection.branch))
                .collect::<Vec<_>>()
        });
        self.looking_at_recent = Some(cx.spawn(async move |desk, cx| {
            let found = looking.await;
            let _ = desk.update(cx, |desk, cx| {
                for recent in &mut desk.chooser.recent {
                    let known = found.iter().find(|(root, _)| *root == recent.root);
                    recent.branch = known.map(|(_, branch)| branch.clone());
                }
                desk.refresh_chooser(cx);
            });
        }));
    }

    fn show_chooser(&self, cx: &mut Context<Self>) {
        let model = self.chooser.clone();
        self.shell.update(cx, |shell, cx| shell.choose(model, cx));
    }

    pub(crate) fn refresh_chooser(&self, cx: &mut Context<Self>) {
        let model = self.chooser.clone();
        let chooser = self.shell.read(cx).chooser.clone();
        chooser.update(cx, |chooser, cx| chooser.set(model, cx));
    }

    pub(crate) fn leave_chooser(&mut self, cx: &mut Context<Self>) {
        self.choose_anew();
        self.chooser.is_busy = false;
        self.chooser.chosen = None;
        self.chooser.trouble = None;
        let model = self.chooser.clone();
        self.shell
            .update(cx, |shell, cx| shell.leave_choosing(model, cx));
    }

    pub(crate) fn wear(&self, system: WindowAppearance, cx: &mut Context<Self>) {
        let theme = self.settings().theme;
        wear(Scheme::of(theme, system), theme, cx);
    }

    pub(crate) fn toast(&self, toast: Toast, cx: &mut Context<Self>) {
        let toasts = self.shell.read(cx).toasts.clone();
        toasts.update(cx, |toasts, cx| toasts.show(toast, cx));
    }

    pub(crate) fn withdraw(&self, is_about: impl Fn(&Msg) -> bool, cx: &mut Context<Self>) {
        let toasts = self.shell.read(cx).toasts.clone();
        toasts.update(cx, |toasts, cx| toasts.withdraw(is_about, cx));
    }

    pub fn remember_window(
        &mut self,
        place: WindowPlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_settled = !self.shell.read(cx).is_choosing();
        let can_be_kept = self.settings_model.broken.is_none();
        if is_settled && can_be_kept && self.settings().window != Some(place) {
            self.change_settings(SettingChange::WindowPlace(place), window, cx);
        }
    }

    fn choose_anew(&mut self) -> u64 {
        self.looking = None;
        self.choice += 1;
        self.choice
    }

    pub fn inspect(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.choose_anew();
        self.chooser.chosen = None;
        self.chooser.trouble = None;
        self.chooser.is_busy = true;
        self.show_chooser(cx);
        let app = self.backend.app.clone();
        let path = folder.clone();
        let looking = cx.background_spawn(async move {
            if path.is_file() {
                return Err(TroubleReason::NotAFolder);
            }
            let root = WorkspaceRoot::new(path).map_err(|_| TroubleReason::NotAFolder)?;
            app.inspect(&root)
                .map_err(|error| trouble::of_a_folder(&error))
        });
        self.looking = Some(cx.spawn(async move |desk, cx| {
            let found = looking.await;
            let _ = desk.update(cx, |desk, cx| {
                desk.chooser.is_busy = false;
                match found {
                    Ok(inspection) => desk.chooser.chosen = Some(inspection),
                    Err(reason) => {
                        desk.chooser.trouble = Some(Trouble {
                            path: folder,
                            reason,
                        });
                    }
                }
                desk.show_chooser(cx);
            });
        }));
    }

    pub fn open(&mut self, root: WorkspaceRoot, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self.choose_anew();
        self.chooser.is_busy = true;
        self.chooser.trouble = None;
        self.refresh_chooser(cx);
        let app = self.backend.app.clone();
        let wanted = root.clone();
        let (sink, inbox) = session::line();
        let opening = cx.background_spawn(async move {
            let session = app.open(&wanted, sink)?;
            let found = app.inspect(&wanted).map(|inspection| inspection.found);
            let sight = Sight::first(&session);
            Ok((session, sight, found.unwrap_or_default()))
        });
        cx.spawn_in(window, async move |desk, cx| {
            let opened = opening.await;
            let _ = desk.update_in(cx, |desk, window, cx| {
                if desk.choice != choice {
                    if let Ok((session, ..)) = opened {
                        Self::close_in_background(session, cx);
                        desk.list_recent(cx);
                    }
                    return;
                }
                desk.chooser.is_busy = false;
                match opened {
                    Ok((session, sight, found)) => {
                        let arrival = Arrival {
                            session,
                            sight,
                            found,
                            inbox,
                        };
                        desk.arrive(arrival, window, cx);
                    }
                    Err(error) => {
                        desk.chooser.trouble = Some(Trouble {
                            path: root.as_path().to_owned(),
                            reason: trouble::of_opening(&error),
                        });
                        desk.show_chooser(cx);
                        desk.follow_the_page(window, cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn finish(&mut self, cx: &mut Context<Self>) {
        self.keep_the_last_edit(cx);
        let typed = self.shell.read(cx).request.read(cx).typed_and_not_left(cx);
        if let Some((place, change)) = typed {
            self.put_in_the_draft(&place, change, cx);
        }
        self.save_the_card_at_once(cx);
        let _ = self.backend.app.settings().write();
        if let Some(open) = &self.open {
            let _ = open.session.flush();
        }
        self.git_runs.stop_and_wait(TIME_TO_END_GIT);
        self.close_what_was_not_entered();
        if let Some(open) = self.open.take() {
            let session = open.session.clone();
            drop(open);
            session.wait_for_stopped_sends(TIME_TO_END_SENDS);
            let _ = session.close();
        }
    }

    fn open_editor(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.shell.read(cx).workspace.root.clone() else {
            return;
        };
        let app = self.backend.app.clone();
        let folder = root.clone();
        let opening = cx.background_spawn(async move { app.open_in_editor(&folder) });
        cx.spawn(async move |desk, cx| {
            let opened = opening.await;
            let _ = desk.update(cx, |desk, cx| {
                let toast = match opened {
                    Ok(()) => Toast::Done(Msg::BranchOpening {
                        path: home_path(root.as_path()).to_string(),
                    }),
                    Err(EditorError::NotInstalled) => Toast::Problem(Msg::BranchNoEditor),
                    Err(EditorError::DidNotStart(_)) => Toast::Problem(Msg::BranchEditorFailed),
                };
                desk.toast(toast, cx);
            });
        })
        .detach();
    }

    pub(crate) fn open_page(&self, address: String, cx: &mut Context<Self>) {
        let browser = self.backend.browser.clone();
        let opening = cx.background_spawn(async move { browser.open_page(&address) });
        cx.spawn(async move |desk, cx| {
            if opening.await.is_err() {
                let _ = desk.update(cx, |desk, cx| {
                    desk.toast(Toast::Problem(Msg::FooterNoBrowser), cx);
                });
            }
        })
        .detach();
    }

    fn obey(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::OpenedMenu(menu) => {
                self.follow_the_page(window, cx);
                self.opened_menu(menu, window, cx);
            }
            Command::SwitchLanguage(code) => {
                speak(Language::of(&code), cx);
                self.change_settings(SettingChange::Language(code), window, cx);
                self.set_menu_bar(cx);
            }
            Command::SwitchTheme(theme) => {
                self.change_settings(SettingChange::Theme(theme), window, cx);
                self.wear(window.appearance(), cx);
            }
            Command::ResizeSidebar(width) => self.resize_sidebar(width, window, cx),
            Command::ResizeDevTools(height) => {
                self.change_settings(SettingChange::DevToolsHeight(height), window, cx);
            }
            Command::ShowDevToolsTab(tab) => {
                self.change_settings(SettingChange::DevToolsTab(tab), window, cx);
            }
            Command::HideSidebar(is_hidden) => {
                self.change_settings(SettingChange::SidebarHidden(is_hidden), window, cx);
                self.set_menu_bar(cx);
            }
            Command::ArrangeMenus(order) => {
                self.change_settings(SettingChange::MenuOrder(order), window, cx);
                self.set_menu_bar(cx);
            }
            Command::ReadSettingsAgain => self.read_settings_again(window, cx),
            Command::InspectFolder(folder) => {
                self.inspect(folder, cx);
                self.follow_the_page(window, cx);
            }
            Command::LeaveInspection => {
                self.leave_chooser(cx);
                self.follow_the_page(window, cx);
            }
            Command::OpenWorkspace(root) => {
                if self.shell.read(cx).workspace.root.as_ref() == Some(&root) {
                    self.leave_chooser(cx);
                    self.follow_the_page(window, cx);
                } else {
                    self.open(root, window, cx);
                }
            }
            Command::ForgetWorkspace(root) => {
                self.change_settings(SettingChange::WorkspaceForgotten(root), window, cx);
                self.chooser.trouble = None;
                self.chooser.recent = self.recent(cx);
                self.refresh_chooser(cx);
            }
            Command::LeaveApp => self.leave_the_app(window, cx),
            Command::StayHere => self.stay_here(window, cx),
            Command::LeaveAnyway => self.leave_anyway(window, cx),
            Command::OpenEditor => self.open_editor(cx),
            Command::OpenRepository => self.open_page(REPOSITORY.to_owned(), cx),
            Command::ChangeFilesLayout(layout) => {
                self.change_settings(SettingChange::ChangedFiles(layout), window, cx);
            }
            Command::OpenChanges => self.shell.update(cx, Shell::show_changes),
            Command::OpenDraft => self.open_draft(window, cx),
            Command::OpenChangedEnvironment(file) => {
                self.open_changed_environment(&file, window, cx);
            }
            Command::ReadChangesAgain => self.read_changes_again(window, cx),
            Command::ShowChange { place, choice } => self.show_change(&place, choice, window, cx),
            Command::MoveFiles { place, from, files } => {
                self.move_files(place, from, &files, window, cx);
            }
            Command::Commit {
                place,
                message,
                is_confirmed,
            } => self.commit(place, message, is_confirmed, window, cx),
            Command::StopGit => self.stop_git(),
            Command::Request(command) => self.obey_request(command, window, cx),
            Command::OpenCookies => {
                let panel = self.shell.read(cx).cookies.clone();
                panel.update(cx, |panel, cx| panel.open(window, cx));
            }
            Command::LoadCookies => self.load_cookies(window, cx),
            Command::SaveCookie {
                asked_by,
                before,
                form,
            } => self.save_cookie(asked_by, before, form, window, cx),
            Command::DeleteCookies(scope) => self.delete_cookies(scope, window, cx),
            Command::UndoCookieDelete => self.undo_cookie_delete(window, cx),
            Command::ForgetDeletedCookies => self.forget_deleted_cookies(),
            Command::LoadBranches => {
                self.load_branches(window, cx);
                self.read_changes(window, cx);
            }
            Command::InitGit(root) => self.init_git(&root, window, cx),
            Command::SwitchBranch { root, branch } => self.switch_git(&root, branch, window, cx),
            Command::LeaveSwitchTrouble => self.leave_switch_trouble(cx),
            Command::LoadMoreCommits => self.load_more_commits(window, cx),
            Command::UseEnvironment(document) => self.use_environment(document, window, cx),
            Command::ShowEnvironment(document) => self.show_environment(document, window, cx),
            Command::Search(text) => self.search(&text, cx),
            Command::RevealRequest(path) => self.reveal_request(path, window, cx),
            Command::CreateEnvironment(name) => self.create_environment(name, window, cx),
            Command::Edit(edit) => self.take_the_edit(edit, window, cx),
            Command::RevealSecret { document, name } => {
                self.reveal_secret(document, name, window, cx);
            }
            Command::CopyVariable { document, name } => {
                self.copy_variable(document, name, window, cx);
            }
            Command::CopyStray { index, text } => self.copy_stray(index, &text, cx),
            Command::SaveLocalValue { document, name } => {
                self.save_local_value(document, name, window, cx);
            }
            Command::ForgetScriptValue { document, name } => {
                self.forget_script_value(document, name, window, cx);
            }
            Command::RenameEnvironment { document, name } => {
                self.rename_environment(document, name, window, cx);
            }
            Command::DuplicateEnvironment { document, name } => {
                self.duplicate_environment(document, name, window, cx);
            }
            Command::AskToDelete(document) => self.ask_to_delete(document, window, cx),
            Command::LeaveDeletion => self.leave_deletion(window, cx),
            Command::DeleteEnvironment(document) => self.delete_environment(document, window, cx),
            Command::SaveEnvironment(document) => self.save_environment(document, window, cx),
            Command::AnswerGuard { document, kept } => {
                self.answer_guard(document, kept, window, cx);
            }
            Command::LeaveGuard => self.leave_guard(window, cx),
            Command::KeepDraft(document) => self.keep_draft(&document, window, cx),
            Command::TakeFile(document) => self.take_file(document, window, cx),
            Command::ReviewSource(document) => self.review_source(&document, window, cx),
            Command::ConfirmSource { document, key } => {
                self.confirm_source(document, key, window, cx);
            }
            Command::LeaveNotice => self.leave_notice(window, cx),
            Command::LeaveExposed => self.leave_exposed(window, cx),
            Command::ReadImport {
                document,
                kind,
                file,
                service,
            } => self.read_import(document, kind, file, service, window, cx),
            Command::ChooseImported { name, is_chosen } => {
                self.change_imported(&name, |row| row.is_chosen = is_chosen, window, cx);
            }
            Command::LabelImported { name, is_secret } => {
                self.change_imported(&name, |row| row.is_secret = is_secret, window, cx);
            }
            Command::Import => self.import(window, cx),
            Command::LeaveImport => self.leave_import(window, cx),
            Command::PrepareExport {
                document,
                format,
                with_secrets,
            } => self.prepare_export(&document, format, with_secrets, window, cx),
            Command::Export {
                document,
                format,
                with_secrets,
                file,
            } => self.export(document, format, with_secrets, file, window, cx),
            Command::LeaveExport => self.leave_export(window, cx),
            Command::ShowHistory {
                menu,
                period,
                who,
                branch,
            } => self.show_history(menu, period, who, branch, window, cx),
            Command::LoadMoreHistory => self.load_more_history(window, cx),
            Command::LoadHistoryBodies(of) => self.load_history_bodies(of, window, cx),
            Command::WriteHistoryAgain => self.write_history_again(window, cx),
            Command::ChangeLimits(limits) => self.change_limits(limits, false, window, cx),
            Command::LowerLimits(limits) => self.change_limits(limits, true, window, cx),
            Command::KeepLimits => self.keep_limits(window, cx),
            Command::MeasureClearing(clearing) => self.measure_clearing(clearing, window, cx),
            Command::ClearHistory(clearing) => self.clear_history(clearing, window, cx),
        }
    }

    pub(crate) fn set_menu_bar(&self, cx: &mut Context<Self>) {
        let settings = self.settings();
        let rail = self.shell.read(cx).rail.clone();
        rail.update(cx, |rail, cx| {
            rail.set_order(settings.menu_order.menus(), cx)
        });
        set_menu_bar(&settings, cx);
    }

    fn search(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(open) = &self.open else {
            return;
        };
        let no_name = without_word_ends(&Msg::RequestNewRequest.text(cx));
        let found = open
            .session
            .search_with_words_for_no_name(text, &no_name, RESULTS_SHOWN);
        let search = self.shell.read(cx).search.clone();
        search.update(cx, |search, cx| search.show_found(found, cx));
    }

    pub(crate) fn reveal_request(
        &mut self,
        path: DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &self.open {
            open.session.show_groups_around(&path);
        }
        self.obey_request(RequestCommand::Show(path), window, cx);
    }

    fn resize_sidebar(&mut self, width: SidebarWidth, window: &mut Window, cx: &mut Context<Self>) {
        let sidebar = self.shell.read(cx).sidebar.clone();
        sidebar.update(cx, |sidebar, cx| sidebar.set_width(width, cx));
        self.change_settings(SettingChange::SidebarWidth(width), window, cx);
    }
}

impl gpui_kit::Render for Desk {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        self.shell.clone()
    }
}
