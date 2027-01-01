use pirap_application::session::{CookieForm, CookiePlace, CookieScope};
use std::path::PathBuf;

use gpui_kit::{App, AppContext as _, Entity, EventEmitter};
use pirap_application::ports::HistoryCursor;
use pirap_application::session::NewName;
use pirap_domain::history::ExportFormat;
use pirap_domain::{
    BranchKey, BranchName, DevToolsHeight, DevToolsTab, DocPath, FilesLayout, HistoryLimits,
    HistoryMenu, ImportKind, LanguageCode, MenuOrder, SecretValue, SidebarWidth, Theme, VarName,
    WorkspaceRoot,
};

use crate::screens::cookies::model::FormId;
use crate::screens::environment::model::{Edit, Kept};
use crate::screens::git::model::{FileChoice, FilePath, GitPlace, Side};
use crate::screens::history::model::{Period, WhoFilter};
use crate::screens::request::model::RequestCommand;
use crate::screens::settings::model::Clearing;
use crate::shared::Menu;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    OpenedMenu(Menu),
    SwitchLanguage(LanguageCode),
    SwitchTheme(Theme),
    ResizeSidebar(SidebarWidth),
    ResizeDevTools(DevToolsHeight),
    ShowDevToolsTab(DevToolsTab),
    HideSidebar(bool),
    ArrangeMenus(MenuOrder),
    ReadSettingsAgain,
    InspectFolder(PathBuf),
    LeaveInspection,
    OpenWorkspace(WorkspaceRoot),
    ForgetWorkspace(WorkspaceRoot),
    LeaveApp,
    StayHere,
    LeaveAnyway,
    OpenCookies,
    LoadCookies,
    SaveCookie {
        asked_by: FormId,
        before: Option<CookiePlace>,
        form: CookieForm,
    },
    DeleteCookies(CookieScope),
    UndoCookieDelete,
    ForgetDeletedCookies,
    LoadBranches,
    LoadMoreCommits,
    InitGit(WorkspaceRoot),
    SwitchBranch {
        root: WorkspaceRoot,
        branch: BranchName,
    },
    LeaveSwitchTrouble,
    OpenEditor,
    OpenRepository,
    ChangeFilesLayout(FilesLayout),
    OpenChanges,
    OpenDraft,
    OpenChangedEnvironment(FilePath),
    ReadChangesAgain,
    ShowChange {
        place: GitPlace,
        choice: FileChoice,
    },
    MoveFiles {
        place: GitPlace,
        from: Side,
        files: Vec<FilePath>,
    },
    Commit {
        place: GitPlace,
        message: String,
        is_confirmed: bool,
    },
    StopGit,
    Request(RequestCommand),
    UseEnvironment(Option<DocPath>),
    ShowEnvironment(DocPath),
    Search(String),
    RevealRequest(DocPath),
    CreateEnvironment(NewName),
    Edit(Edit),
    RevealSecret {
        document: DocPath,
        name: VarName,
    },
    CopyVariable {
        document: DocPath,
        name: VarName,
    },
    CopyStray {
        index: usize,
        text: SecretValue,
    },
    SaveLocalValue {
        document: DocPath,
        name: VarName,
    },
    ForgetScriptValue {
        document: DocPath,
        name: VarName,
    },
    RenameEnvironment {
        document: DocPath,
        name: NewName,
    },
    DuplicateEnvironment {
        document: DocPath,
        name: NewName,
    },
    AskToDelete(DocPath),
    LeaveDeletion,
    DeleteEnvironment(DocPath),
    SaveEnvironment(DocPath),
    AnswerGuard {
        document: DocPath,
        kept: Kept,
    },
    LeaveGuard,
    KeepDraft(DocPath),
    TakeFile(DocPath),
    ReviewSource(DocPath),
    ConfirmSource {
        document: DocPath,
        key: String,
    },
    LeaveNotice,
    LeaveExposed,
    ReadImport {
        document: Option<DocPath>,
        kind: ImportKind,
        file: Option<PathBuf>,
        service: Option<String>,
    },
    ChooseImported {
        name: VarName,
        is_chosen: bool,
    },
    LabelImported {
        name: VarName,
        is_secret: bool,
    },
    Import,
    LeaveImport,
    PrepareExport {
        document: DocPath,
        format: ExportFormat,
        with_secrets: bool,
    },
    Export {
        document: DocPath,
        format: ExportFormat,
        with_secrets: bool,
        file: PathBuf,
    },
    LeaveExport,
    ShowHistory {
        menu: HistoryMenu,
        period: Period,
        who: WhoFilter,
        branch: Option<BranchKey>,
    },
    LoadMoreHistory,
    LoadHistoryBodies(HistoryCursor),
    WriteHistoryAgain,
    ChangeLimits(HistoryLimits),
    LowerLimits(HistoryLimits),
    KeepLimits,
    MeasureClearing(Clearing),
    ClearHistory(Clearing),
}

pub struct Requests;

impl EventEmitter<Command> for Requests {}

#[derive(Clone)]
pub struct Outbox(Entity<Requests>);

impl Outbox {
    pub fn new(cx: &mut App) -> Self {
        Self(cx.new(|_| Requests))
    }

    pub fn send(&self, command: Command, cx: &mut App) {
        self.0.update(cx, |_, cx| cx.emit(command));
    }

    pub fn requests(&self) -> &Entity<Requests> {
        &self.0
    }
}
