use std::path::PathBuf;

use gpui_kit::TestAppContext;
use pirap_application::ports::{
    DocumentStore as _, FoundFile, LocalChanges, SecretChanges, WatchEvent,
};
use pirap_application::testing::{MemoryDocuments, MemoryGit, MemoryWorkspace};
use pirap_domain::{
    BranchKey, DocPath, Document, Environment, Head, ImportKind, SecretMap, SecretSlot,
    SecretValue, Settings, Variable, VariableValue, WorkspaceRoot,
};
use pirap_ui::dev::states::{branch_name, environment, root, variable};
use pirap_ui::shared::{Command, Menu};

use super::{Fakes, Opened, open, open_as_saved};

pub const SHOP: &str = "/work/shop";

pub struct Shop {
    pub fakes: Fakes,
    pub root: WorkspaceRoot,
    pub workspace: MemoryWorkspace,
}

pub fn head(branch: &str) -> Head {
    Head {
        branch: BranchKey::Named(branch_name(branch)),
        commit: None,
    }
}

pub fn no_git() -> Head {
    Head {
        branch: BranchKey::NoGit,
        commit: None,
    }
}

pub fn values(values: &[(&str, &str)]) -> Document {
    Document::Environment(Environment {
        variables: values
            .iter()
            .map(|(name, value)| Variable::plain(variable(name), *value))
            .collect(),
        ..Environment::default()
    })
}

pub fn dev_document() -> Document {
    let mut document = values(&[("base_url", "http://localhost:3000"), ("LOG", "info")]);
    if let Document::Environment(environment) = &mut document {
        environment
            .variables
            .push(Variable::secret(variable("api_token")));
    }
    document
}

pub fn env_file() -> PathBuf {
    PathBuf::from(SHOP).join(".env")
}

pub fn dev() -> DocPath {
    environment("dev")
}

pub fn staging() -> DocPath {
    environment("staging")
}

impl Shop {
    pub fn with(documents: impl IntoIterator<Item = (DocPath, Document)>) -> Self {
        let fakes = Fakes::default();
        let root = root(SHOP);
        let documents = MemoryDocuments::with(documents);
        let workspace = MemoryWorkspace::new(documents, MemoryGit::at(head("main")));
        fakes.workspaces.add(root.clone(), workspace.clone());
        Self {
            fakes,
            root,
            workspace,
        }
    }

    pub fn usual() -> Self {
        let shop = Self::with([
            (dev(), dev_document()),
            (staging(), values(&[("base_url", "https://staging.test")])),
        ]);
        shop.put_secret(&dev(), "api_token", "demo-token-not-real");
        shop
    }

    pub fn put_secret(&self, document: &DocPath, name: &str, value: &str) {
        self.put_secret_in(document, SecretSlot::variable(&variable(name)), value);
    }

    pub fn put_secret_in(&self, document: &DocPath, slot: SecretSlot, value: &str) {
        let changes = SecretChanges {
            set: SecretMap::from([(slot, SecretValue::new(value))]),
            ..SecretChanges::default()
        };
        let documents = &self.workspace.documents;
        documents
            .change_secrets(document, changes)
            .expect("the document is there");
    }

    pub fn put_local(&self, document: &DocPath, name: &str, value: &str) {
        let changes = LocalChanges {
            set: [(variable(name), value.into())].into(),
            ..LocalChanges::default()
        };
        let documents = &self.workspace.documents;
        documents
            .change_locals(document, changes)
            .expect("the document is there");
    }

    pub fn open<'a>(&self, menu: Menu, cx: &'a mut TestAppContext) -> Opened<'a> {
        let app = open(&self.fakes, Settings::default(), cx);
        self.enter(menu, app)
    }

    pub fn open_as_saved<'a>(&self, menu: Menu, cx: &'a mut TestAppContext) -> Opened<'a> {
        let app = open_as_saved(&self.fakes, cx);
        self.enter(menu, app)
    }

    fn enter<'a>(&self, menu: Menu, mut app: Opened<'a>) -> Opened<'a> {
        app.send(Command::OpenWorkspace(self.root.clone()));
        app.click(("menu", menu as usize));
        app
    }

    pub fn edit_outside(&self, document: &DocPath, new: Document) {
        let documents = &self.workspace.documents;
        documents.edit_outside(document.clone(), new);
        self.watch(&WatchEvent::DocumentsChanged(vec![document.clone()]));
    }

    pub fn reads_again(&self, document: &DocPath) {
        self.watch(&WatchEvent::DocumentsChanged(vec![document.clone()]));
    }

    pub fn delete_outside(&self, document: &DocPath) {
        self.workspace.documents.delete_outside(document);
        self.watch(&WatchEvent::DocumentsChanged(vec![document.clone()]));
    }

    pub fn switch_git_to(&self, branch: &str) {
        self.workspace.git.switch_to(head(branch));
        self.watch(&WatchEvent::HeadMoved(head(branch)));
    }

    pub fn take_git_away(&self) {
        self.workspace.git.switch_to(no_git());
        self.watch(&WatchEvent::HeadMoved(no_git()));
    }

    pub fn change_env_file(&self, text: &str) {
        self.fakes.files.put(env_file(), text);
        self.watch(&WatchEvent::SourceFileChanged(env_file()));
    }

    pub fn finds(mut self, kind: ImportKind, file: PathBuf) -> Self {
        let found = FoundFile::Variables { kind, path: file };
        self.workspace.found.push(found);
        let workspace = self.workspace.clone();
        self.fakes.workspaces.add(self.root.clone(), workspace);
        self
    }

    pub fn files_changed(&self) {
        self.watch(&WatchEvent::WorktreeChanged);
    }

    fn watch(&self, event: &WatchEvent) {
        assert_eq!(self.workspace.watcher.send(event), 1);
    }

    pub fn on_disk(&self, document: &DocPath) -> Vec<(String, String)> {
        let documents = &self.workspace.documents;
        let loaded = documents.load(document).expect("the document is there");
        let Document::Environment(environment) = loaded.document else {
            unreachable!("only environments are in this workspace");
        };
        environment
            .variables
            .into_iter()
            .map(|row| {
                let value = match row.value {
                    VariableValue::Plain(text) => text,
                    VariableValue::Secret => "secret".to_owned(),
                };
                (row.name.to_string(), value)
            })
            .collect()
    }

    pub fn secret_on_disk(&self, document: &DocPath, name: &str) -> Option<SecretValue> {
        let documents = &self.workspace.documents;
        let loaded = documents.load(document).expect("the document is there");
        let slot = SecretSlot::variable(&variable(name));
        loaded.secrets.get(&slot).cloned()
    }

    pub fn has_draft(&self, branch: &str, document: &DocPath) -> bool {
        let documents = &self.workspace.documents;
        let draft = documents.load_draft(&head(branch).branch, document);
        draft.expect("the drafts can be read").is_some()
    }
}

pub fn pairs(values: &[(&str, &str)]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}
