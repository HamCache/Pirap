use std::sync::{Arc, Mutex};

use pirap_domain::{
    HistoryLimits, LanguageCode, Settings, SidebarWidth, Theme, Timestamp, WindowPlace,
    WorkspaceRoot,
};

use crate::lock;
use crate::ports::{AppStore, AppStoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingChange {
    Theme(Theme),
    Language(LanguageCode),
    SidebarWidth(SidebarWidth),
    HistoryLimits(HistoryLimits),
    WindowPlace(WindowPlace),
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
    limits_are_chosen: bool,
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
                limits_are_chosen: false,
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
            Err(error) => {
                page.trouble = Some(error);
                page.settings.history_limits_need_an_answer = true;
            }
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
        let are_known = page.trouble.is_none() && !page.settings.history_limits_need_an_answer;
        are_known.then_some(page.settings.history)
    }

    pub fn change(&self, change: SettingChange) {
        let mut page = lock(&self.page);
        match change {
            SettingChange::Theme(theme) => page.settings.theme = theme,
            SettingChange::Language(language) => page.settings.language = language,
            SettingChange::SidebarWidth(width) => page.settings.sidebar_width = width,
            SettingChange::HistoryLimits(limits) => {
                page.settings.history = limits;
                page.settings.history_limits_need_an_answer = false;
                page.limits_are_chosen = true;
            }
            SettingChange::WindowPlace(place) => page.settings.window = Some(place),
            SettingChange::WorkspaceOpened { root, at } => {
                page.settings.remember_workspace(root, at);
            }
            SettingChange::WorkspaceForgotten(root) => page.settings.forget_workspace(&root),
        }
        page.revision += 1;
    }

    pub fn write(&self) -> Result<(), AppStoreError> {
        let _writing = lock(&self.writing);
        if !self.has_changes() {
            return Ok(());
        }
        let is_broken = self.store.load_settings().is_err();
        let (settings, revision) = {
            let mut page = lock(&self.page);
            if is_broken && !page.limits_are_chosen {
                page.settings.history_limits_need_an_answer = true;
            }
            (page.settings.clone(), page.revision)
        };
        self.store.save_settings(&settings)?;
        let mut page = lock(&self.page);
        page.written = revision;
        page.trouble = None;
        if page.revision == revision {
            page.limits_are_chosen = false;
        }
        Ok(())
    }

    fn has_changes(&self) -> bool {
        let page = lock(&self.page);
        page.revision != page.written
    }
}
