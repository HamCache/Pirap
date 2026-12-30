use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    AppContext as _, Context, Entity, SharedString, Subscription, Task, Window, WindowAppearance,
    px, size,
};
use pirap_application::ports::{
    AppStore, Clock, EditorError, EditorOpener, Inspection, StoreError, Workspaces,
};
use pirap_domain::{Settings, SidebarWidth, Theme, WindowPlace, WorkspaceRoot};

use crate::actions::set_menu_bar;
use crate::model::{
    Chooser, Command, Outbox, Recent, SettingsModel, Trouble, TroubleReason, home_path,
};
use crate::parts::Toast;
use crate::shell::Shell;
use crate::text::{Language, Msg, speak};
use crate::theme::{Scheme, wear};

#[derive(Clone)]
pub struct Backend {
    pub app: Arc<dyn AppStore>,
    pub workspaces: Arc<dyn Workspaces>,
    pub editor: Arc<dyn EditorOpener>,
    pub clock: Arc<dyn Clock>,
    pub settings_file: PathBuf,
    pub licences: Option<PathBuf>,
    pub version: SharedString,
}

pub struct Desk {
    pub shell: Entity<Shell>,
    backend: Backend,
    settings: Settings,
    settings_model: SettingsModel,
    chooser: Chooser,
    is_dirty: bool,
    saving: Option<Task<()>>,
    looking: Option<Task<()>>,
    _requests: Subscription,
    _appearance: Subscription,
}

fn trouble_reason(error: &StoreError) -> TroubleReason {
    match error {
        StoreError::NotFound(_) => TroubleReason::NotFound,
        StoreError::Permission(_) => TroubleReason::NoPermission,
        StoreError::NewerFormat { needed, .. } => TroubleReason::NewerFormat(*needed),
        StoreError::Conflict { .. }
        | StoreError::Parse { .. }
        | StoreError::UnsupportedKind(_)
        | StoreError::DiskFull
        | StoreError::Io { .. } => TroubleReason::Unreadable,
    }
}

impl Desk {
    pub fn new(
        backend: Backend,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let outbox = Outbox::new(cx);
        speak(Language::of(&settings.language), cx);
        wear(
            Scheme::of(settings.theme, window.appearance()),
            settings.theme,
            cx,
        );
        set_menu_bar(cx);
        let shell = cx.new(|cx| Shell::new(outbox.clone(), settings.sidebar_width, window, cx));
        let requests =
            cx.subscribe_in(outbox.requests(), window, |desk, _, command, window, cx| {
                desk.obey(command.clone(), window, cx);
            });
        let appearance = cx.observe_window_appearance(window, |desk, window, cx| {
            if desk.settings.theme == Theme::System {
                desk.wear(window.appearance(), cx);
            }
        });
        let settings_model = SettingsModel {
            file: backend.settings_file.clone(),
            licences: backend.licences.clone(),
            version: backend.version.clone(),
            ..SettingsModel::default()
        };
        let mut desk = Self {
            shell,
            backend,
            settings,
            settings_model,
            chooser: Chooser::default(),
            is_dirty: false,
            saving: None,
            looking: None,
            _requests: requests,
            _appearance: appearance,
        };
        desk.chooser.recent = desk.recent();
        desk.show_chooser(cx);
        desk.show_settings(window, cx);
        desk.look_at_recent(cx);
        desk
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    fn recent(&self) -> Vec<Recent> {
        self.settings
            .recent_workspaces
            .iter()
            .map(|recent| Recent {
                root: recent.root.clone(),
                branch: self
                    .chooser
                    .recent
                    .iter()
                    .find(|known| known.root == recent.root)
                    .and_then(|known| known.branch.clone()),
            })
            .collect()
    }

    fn look_at_recent(&mut self, cx: &mut Context<Self>) {
        let workspaces = self.backend.workspaces.clone();
        let roots: Vec<WorkspaceRoot> = self
            .chooser
            .recent
            .iter()
            .map(|recent| recent.root.clone())
            .collect();
        let looking = cx.background_spawn(async move {
            roots
                .into_iter()
                .filter_map(|root| workspaces.inspect(&root).ok())
                .map(|inspection| (inspection.root, inspection.branch))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |desk, cx| {
            let found = looking.await;
            let _ = desk.update(cx, |desk, cx| {
                for recent in &mut desk.chooser.recent {
                    if let Some((_, branch)) = found.iter().find(|(root, _)| *root == recent.root) {
                        recent.branch = Some(branch.clone());
                    }
                }
                desk.refresh_chooser(cx);
            });
        })
        .detach();
    }

    fn show_chooser(&self, cx: &mut Context<Self>) {
        let model = self.chooser.clone();
        self.shell.update(cx, |shell, cx| shell.choose(model, cx));
    }

    fn refresh_chooser(&self, cx: &mut Context<Self>) {
        let model = self.chooser.clone();
        let chooser = self.shell.read(cx).chooser.clone();
        chooser.update(cx, |chooser, cx| chooser.set(model, cx));
    }

    fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = &self.settings;
        self.settings_model.language = settings.language.clone();
        self.settings_model.theme = settings.theme;
        self.settings_model.sidebar_width = settings.sidebar_width;
        self.settings_model.limits = settings.history;
        let model = self.settings_model.clone();
        let screen = self.shell.read(cx).settings.clone();
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    }

    fn wear(&self, system: WindowAppearance, cx: &mut Context<Self>) {
        let theme = self.settings.theme;
        wear(Scheme::of(theme, system), theme, cx);
    }

    fn toast(&self, toast: Toast, cx: &mut Context<Self>) {
        let toasts = self.shell.read(cx).toasts.clone();
        toasts.update(cx, |toasts, cx| toasts.show(toast, cx));
    }

    fn change_settings(
        &mut self,
        change: impl FnOnce(&mut Settings),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings != before {
            self.save_settings(window, cx);
        }
        self.show_settings(window, cx);
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_dirty = true;
        if self.saving.is_some() {
            return;
        }
        self.saving = Some(cx.spawn_in(window, async move |desk, cx| {
            loop {
                let next = desk.update(cx, |desk, _| {
                    if !std::mem::take(&mut desk.is_dirty) {
                        desk.saving = None;
                        return None;
                    }
                    Some((desk.backend.app.clone(), desk.settings.clone()))
                });
                let Ok(Some((app, settings))) = next else {
                    return;
                };
                let saved = cx
                    .background_spawn(async move { app.save_settings(&settings) })
                    .await;
                let _ = desk.update_in(cx, |desk, window, cx| {
                    desk.settings_model.is_saved = saved.is_ok();
                    desk.settings_model.save_failed = saved.is_err();
                    if saved.is_err() {
                        desk.toast(Toast::Problem(Msg::SettingsSaveFailed), cx);
                    }
                    desk.show_settings(window, cx);
                });
            }
        }));
    }

    pub fn finish_saving(&mut self) {
        let is_unsaved = std::mem::take(&mut self.is_dirty) || self.saving.take().is_some();
        if is_unsaved {
            let _ = self.backend.app.save_settings(&self.settings);
        }
    }

    pub fn remember_window(
        &mut self,
        place: WindowPlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_settled = !self.shell.read(cx).is_choosing();
        if is_settled && self.settings.window != Some(place) {
            self.settings.window = Some(place);
            self.save_settings(window, cx);
        }
    }

    pub fn inspect(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.chooser.chosen = None;
        self.chooser.trouble = None;
        self.chooser.is_busy = true;
        self.show_chooser(cx);
        let workspaces = self.backend.workspaces.clone();
        let path = folder.clone();
        let looking = cx.background_spawn(async move {
            if path.is_file() {
                return Err(TroubleReason::NotAFolder);
            }
            let root = WorkspaceRoot::new(path).map_err(|_| TroubleReason::NotAFolder)?;
            workspaces
                .inspect(&root)
                .map_err(|error| trouble_reason(&error))
        });
        self.looking = Some(cx.spawn(async move |desk, cx| {
            let found: Result<Inspection, TroubleReason> = looking.await;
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
        self.chooser.is_busy = true;
        self.chooser.trouble = None;
        self.refresh_chooser(cx);
        let workspaces = self.backend.workspaces.clone();
        let wanted = root.clone();
        let opening = cx.background_spawn(async move { workspaces.open(&wanted) });
        self.looking = Some(cx.spawn_in(window, async move |desk, cx| {
            let opened = opening.await;
            let _ = desk.update_in(cx, |desk, window, cx| {
                desk.chooser.is_busy = false;
                desk.chooser.chosen = None;
                match opened {
                    Ok(workspace) => {
                        let now = desk.backend.clock.now();
                        let root = workspace.root;
                        desk.change_settings(
                            |settings| settings.remember_workspace(root.clone(), now),
                            window,
                            cx,
                        );
                        desk.chooser.recent = desk.recent();
                        desk.refresh_chooser(cx);
                        if desk.settings.window.is_none() {
                            let (width, height) = crate::window::FULL;
                            window.resize(size(px(width), px(height)));
                        }
                        desk.shell.update(cx, |shell, cx| shell.enter(root, cx));
                    }
                    Err(error) => {
                        desk.chooser.trouble = Some(Trouble {
                            path: root.as_path().to_owned(),
                            reason: trouble_reason(&error),
                        });
                        desk.show_chooser(cx);
                    }
                }
            });
        }));
    }

    fn open_editor(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.shell.read(cx).workspace.root.clone() else {
            return;
        };
        let editor = self.backend.editor.clone();
        let folder = root.clone();
        let opening = cx.background_spawn(async move { editor.open_folder(&folder) });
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

    fn obey(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::SwitchLanguage(code) => {
                speak(Language::of(&code), cx);
                set_menu_bar(cx);
                self.change_settings(|settings| settings.language = code, window, cx);
            }
            Command::SwitchTheme(theme) => {
                self.change_settings(|settings| settings.theme = theme, window, cx);
                self.wear(window.appearance(), cx);
            }
            Command::ResizeSidebar(width) => self.resize_sidebar(width, window, cx),
            Command::InspectFolder(folder) => self.inspect(folder, cx),
            Command::LeaveInspection => {
                self.chooser.chosen = None;
                self.chooser.trouble = None;
                let model = self.chooser.clone();
                self.shell
                    .update(cx, |shell, cx| shell.leave_choosing(model, cx));
            }
            Command::OpenWorkspace(root) => {
                if self.shell.read(cx).workspace.root.as_ref() != Some(&root) {
                    self.open(root, window, cx);
                } else {
                    self.chooser.chosen = None;
                    let model = self.chooser.clone();
                    self.shell
                        .update(cx, |shell, cx| shell.leave_choosing(model, cx));
                }
            }
            Command::ForgetWorkspace(root) => {
                self.change_settings(|settings| settings.forget_workspace(&root), window, cx);
                self.chooser.trouble = None;
                self.chooser.recent = self.recent();
                self.refresh_chooser(cx);
            }
            Command::OpenEditor => self.open_editor(cx),
            Command::ReadSettingsAgain
            | Command::LoadBranches
            | Command::LoadMoreCommits
            | Command::UseEnvironment(_)
            | Command::ShowEnvironment(_)
            | Command::CreateEnvironment(_)
            | Command::EditVariable { .. }
            | Command::AddVariable { .. }
            | Command::RevealSecret { .. }
            | Command::CopyVariable { .. }
            | Command::SaveLocalValue { .. }
            | Command::SaveEnvironment(_)
            | Command::AnswerGuard { .. }
            | Command::LeaveGuard
            | Command::KeepDraft(_)
            | Command::TakeFile(_)
            | Command::ReviewSource(_)
            | Command::LeaveNotice
            | Command::ReadImport { .. }
            | Command::ChooseImported { .. }
            | Command::LabelImported { .. }
            | Command::Import
            | Command::LeaveImport
            | Command::PrepareExport(_)
            | Command::Export { .. }
            | Command::LeaveExport
            | Command::ShowHistory { .. }
            | Command::LoadMoreHistory
            | Command::WriteHistoryAgain
            | Command::ChangeLimits(_)
            | Command::LowerLimits(_)
            | Command::KeepLimits
            | Command::MeasureClearing(_)
            | Command::ClearHistory(_) => {}
        }
    }

    fn resize_sidebar(&mut self, width: SidebarWidth, window: &mut Window, cx: &mut Context<Self>) {
        let sidebar = self.shell.read(cx).sidebar.clone();
        sidebar.update(cx, |sidebar, cx| sidebar.set_width(width, cx));
        self.change_settings(|settings| settings.sidebar_width = width, window, cx);
    }
}

impl gpui_kit::Render for Desk {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
        self.shell.clone()
    }
}
