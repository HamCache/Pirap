use std::path::PathBuf;

use gpui_kit::{App, AppContext as _, Entity, EventEmitter};
use pirap_domain::history::ExportFormat;
use pirap_domain::{
    BranchKey, DocPath, FileStem, HistoryLimits, HistoryMenu, ImportKind, LanguageCode,
    SidebarWidth, Theme, VarName, WorkspaceRoot,
};

use super::{Clearing, Kept, NewVariable, Period, VariableEdit, WhoFilter};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    SwitchLanguage(LanguageCode),
    SwitchTheme(Theme),
    ResizeSidebar(SidebarWidth),
    ReadSettingsAgain,
    InspectFolder(PathBuf),
    LeaveInspection,
    OpenWorkspace(WorkspaceRoot),
    ForgetWorkspace(WorkspaceRoot),
    LoadBranches,
    LoadMoreCommits,
    OpenEditor,
    UseEnvironment(Option<DocPath>),
    ShowEnvironment(DocPath),
    CreateEnvironment(FileStem),
    EditVariable {
        document: DocPath,
        name: VarName,
        edit: VariableEdit,
    },
    AddVariable {
        document: DocPath,
        variable: NewVariable,
    },
    RevealSecret {
        document: DocPath,
        name: VarName,
    },
    CopyVariable {
        document: DocPath,
        name: VarName,
    },
    SaveLocalValue {
        document: DocPath,
        name: VarName,
    },
    SaveEnvironment(DocPath),
    AnswerGuard {
        document: DocPath,
        kept: Kept,
    },
    LeaveGuard,
    KeepDraft(DocPath),
    TakeFile(DocPath),
    ReviewSource(DocPath),
    LeaveNotice,
    ReadImport {
        document: Option<DocPath>,
        kind: ImportKind,
        file: Option<PathBuf>,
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
    PrepareExport(DocPath),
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
