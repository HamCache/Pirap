use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pirap_application::ports::{HistoryQuery, StoreError, WatchEvent};
use pirap_application::session::{Notice, WorkspaceSession};
use pirap_application::testing::{
    CountingIds, LineCodec, ManualClock, MemoryApp, MemoryDocuments, MemoryFiles, MemoryGit,
    MemoryWorkspace, MemoryWorkspaces, RecordingEditor,
};
use pirap_application::{App, AppPorts, RowValue, VariableEdit};
use pirap_domain::{
    Actor, BranchKey, DocPath, Document, Environment, Event, Head, HistoryFilter, HistoryMenu,
    SecretMap, SecretSlot, SecretValue, Timestamp, VarName, Variable, WorkspaceRoot,
};

pub const DAY: i64 = 24 * 60 * 60 * 1000;

pub fn name(text: &str) -> VarName {
    VarName::parse(text).unwrap()
}

pub fn slot(text: &str) -> SecretSlot {
    SecretSlot::variable(&name(text))
}

pub fn dev() -> DocPath {
    "environments/dev.yaml".parse().unwrap()
}

pub fn staging() -> DocPath {
    "environments/staging.yaml".parse().unwrap()
}

pub fn environment(values: &[(&str, &str)]) -> Document {
    Document::Environment(Environment {
        variables: values
            .iter()
            .map(|(variable, value)| Variable::plain(name(variable), *value))
            .collect(),
        ..Environment::default()
    })
}

pub fn branch(text: &str) -> BranchKey {
    format!("branch:{text}").parse().unwrap()
}

pub fn head(text: &str) -> Head {
    Head {
        branch: branch(text),
        commit: None,
    }
}

pub fn set(variable: &str, value: &str) -> VariableEdit {
    VariableEdit::SetValue {
        name: name(variable),
        value: SecretValue::new(value),
    }
}

pub struct Lab {
    pub root: WorkspaceRoot,
    pub workspace: MemoryWorkspace,
    pub ports: AppPorts,
    pub app: App,
    pub files: Arc<MemoryFiles>,
    pub clock: Arc<ManualClock>,
    pub notices: Arc<Mutex<Vec<Notice>>>,
}

impl Lab {
    pub fn new(documents: impl IntoIterator<Item = (DocPath, Document)>) -> Self {
        Self::with_store(Arc::new(MemoryApp::default()), documents)
    }

    pub fn with_store(
        store: Arc<MemoryApp>,
        documents: impl IntoIterator<Item = (DocPath, Document)>,
    ) -> Self {
        let root = WorkspaceRoot::new("/work/shop").unwrap();
        let workspace = MemoryWorkspace::new(
            MemoryDocuments::with(documents),
            MemoryGit::at(head("main")),
        );
        let workspaces = MemoryWorkspaces::default();
        workspaces.add(root.clone(), workspace.clone());
        let files = Arc::new(MemoryFiles::default());
        let clock = Arc::new(ManualClock::at(Timestamp::from_millis(100 * DAY)));
        let ports = AppPorts {
            workspaces: Arc::new(workspaces),
            store,
            clock: clock.clone(),
            ids: Arc::new(CountingIds::default()),
            editor: Arc::new(RecordingEditor::default()),
            codec: Arc::new(LineCodec),
            files: files.clone(),
        };
        Self {
            root,
            workspace,
            app: App::start(ports.clone()),
            ports,
            files,
            clock,
            notices: Arc::default(),
        }
    }

    pub fn open(&self) -> Arc<WorkspaceSession> {
        let notices = self.notices.clone();
        let sink = Arc::new(move |notice| notices.lock().unwrap().push(notice));
        self.app.open(&self.root, sink).unwrap()
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut self.notices.lock().unwrap())
    }

    pub fn switch_git_to(&self, text: &str) {
        self.workspace.git.switch_to(head(text));
        self.workspace
            .watcher
            .send(&WatchEvent::HeadMoved(head(text)));
    }

    pub fn edit_outside(&self, path: &DocPath, document: Document) {
        self.workspace
            .documents
            .edit_outside(path.clone(), document);
        self.workspace
            .watcher
            .send(&WatchEvent::DocumentsChanged(vec![path.clone()]));
    }

    pub fn put_secret(&self, path: &DocPath, variable: &str, value: &str) {
        use pirap_application::ports::{DocumentStore, SecretChanges};
        let set = SecretMap::from([(slot(variable), SecretValue::new(value))]);
        let changes = SecretChanges {
            set,
            ..SecretChanges::default()
        };
        self.workspace
            .documents
            .change_secrets(path, changes)
            .unwrap();
    }

    pub fn put_secret_of_a_script(&self, path: &DocPath, variable: &str, value: &str) {
        use pirap_application::ports::{DocumentStore, SecretChanges};
        let slot = SecretSlot::set_by_a_script(&name(variable));
        let changes = SecretChanges {
            set: SecretMap::from([(slot, SecretValue::new(value))]),
            ..SecretChanges::default()
        };
        self.workspace
            .documents
            .change_secrets(path, changes)
            .unwrap();
    }

    pub fn put_local(&self, path: &DocPath, variable: &str, value: &str) {
        use pirap_application::ports::{DocumentStore, LocalChanges};
        let changes = LocalChanges {
            set: [(name(variable), value.into())].into(),
            ..LocalChanges::default()
        };
        self.workspace
            .documents
            .change_locals(path, changes)
            .unwrap();
    }

    pub fn on_disk(&self, path: &DocPath) -> Result<(Document, SecretMap), StoreError> {
        use pirap_application::ports::DocumentStore;
        let loaded = self.workspace.documents.load(path)?;
        Ok((loaded.document, loaded.secrets))
    }

    pub fn draft_on_disk(&self, on: &str, path: &DocPath) -> Option<(String, SecretMap)> {
        use pirap_application::ports::DocumentStore;
        let draft = self.workspace.documents.load_draft(&branch(on), path);
        let draft = draft.unwrap()?;
        Some((serde_json::to_string(&draft.draft).unwrap(), draft.secrets))
    }

    pub fn events(&self) -> Vec<(Actor, Event)> {
        let written = self.workspace.history.written();
        written
            .into_iter()
            .map(|entry| (entry.stamp.actor, entry.event))
            .collect()
    }

    pub fn history_text(&self) -> String {
        serde_json::to_string(&self.workspace.history.written()).unwrap()
    }
}

pub fn shown(session: &WorkspaceSession, path: &DocPath) -> Vec<(String, String)> {
    let view = session.document(path).expect("the document is open");
    view.rows
        .into_iter()
        .map(|row| {
            let value = match row.value {
                RowValue::Plain(text) => text,
                RowValue::FromScript(text) => format!("script:{text}"),
                RowValue::Secret {
                    is_on_this_computer: true,
                } => "***".to_owned(),
                RowValue::Secret {
                    is_on_this_computer: false,
                } => "missing".to_owned(),
            };
            (row.name.to_string(), value)
        })
        .collect()
}

pub fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

pub fn query() -> HistoryQuery {
    HistoryQuery {
        menu: HistoryMenu::Workspace,
        filter: HistoryFilter::default(),
        older_than: None,
        limit: std::num::NonZeroUsize::new(100).unwrap(),
    }
}

pub fn env_file() -> PathBuf {
    PathBuf::from("/work/shop/.env")
}
