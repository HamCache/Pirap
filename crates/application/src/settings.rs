use std::sync::{Arc, Mutex};

use pirap_domain::{
    HistoryLimits, LanguageCode, Settings, SidebarWidth, Theme, Timestamp, WorkspaceRoot,
};

use crate::lock;
use crate::ports::{AppStore, AppStoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingChange {
    Theme(Theme),
    Language(LanguageCode),
    SidebarWidth(SidebarWidth),
    HistoryLimits(HistoryLimits),
    WorkspaceOpened { root: WorkspaceRoot, at: Timestamp },
    WorkspaceForgotten(WorkspaceRoot),
}

pub struct SettingsBook {
    store: Arc<dyn AppStore>,
    writing: Mutex<()>,
    page: Mutex<Page>,
}

struct Page {
    settings: Settings,
    trouble: Option<AppStoreError>,
    revision: u64,
    written: u64,
}

impl SettingsBook {
    pub fn read(store: Arc<dyn AppStore>) -> Self {
        let book = Self {
            store,
            writing: Mutex::new(()),
            page: Mutex::new(Page {
                settings: Settings::default(),
                trouble: None,
                revision: 0,
                written: 0,
            }),
        };
        book.read_again();
        book
    }

    pub fn read_again(&self) {
        let _writing = lock(&self.writing);
        let read = self.store.load_settings();
        let mut page = lock(&self.page);
        if page.revision != page.written {
            return;
        }
        match read {
            Ok(settings) => {
                page.settings = settings;
                page.trouble = None;
            }
            Err(error) => page.trouble = Some(error),
        }
    }

    pub fn current(&self) -> Settings {
        lock(&self.page).settings.clone()
    }

    pub fn trouble(&self) -> Option<AppStoreError> {
        lock(&self.page).trouble.clone()
    }

    pub fn history_limits(&self) -> Option<HistoryLimits> {
        let page = lock(&self.page);
        page.trouble.is_none().then_some(page.settings.history)
    }

    pub fn change(&self, change: SettingChange) {
        let mut page = lock(&self.page);
        match change {
            SettingChange::Theme(theme) => page.settings.theme = theme,
            SettingChange::Language(language) => page.settings.language = language,
            SettingChange::SidebarWidth(width) => page.settings.sidebar_width = width,
            SettingChange::HistoryLimits(limits) => page.settings.history = limits,
            SettingChange::WorkspaceOpened { root, at } => {
                page.settings.remember_workspace(root, at);
            }
            SettingChange::WorkspaceForgotten(root) => page.settings.forget_workspace(&root),
        }
        page.revision += 1;
    }

    pub fn write(&self) -> Result<(), AppStoreError> {
        let _writing = lock(&self.writing);
        let (settings, revision) = {
            let page = lock(&self.page);
            if page.revision == page.written {
                return Ok(());
            }
            (page.settings.clone(), page.revision)
        };
        self.store.save_settings(&settings)?;
        let mut page = lock(&self.page);
        page.written = revision;
        page.trouble = None;
        Ok(())
    }
}
