use std::mem::discriminant;
use std::sync::{Arc, Mutex};

use pirap_domain::{
    DevToolsHeight, DevToolsTab, FilesLayout, HistoryLimits, LanguageCode, MenuOrder, Settings,
    SidebarWidth, Theme, Timestamp, WindowPlace, WorkspaceRoot,
};

use crate::lock;
use crate::ports::{AppStore, AppStoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingChange {
    Theme(Theme),
    Language(LanguageCode),
    SidebarWidth(SidebarWidth),
    SidebarHidden(bool),
    ChangedFiles(FilesLayout),
    MenuOrder(MenuOrder),
    DevToolsHeight(DevToolsHeight),
    DevToolsTab(DevToolsTab),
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
    waiting: Vec<(u64, SettingChange)>,
    last_change: u64,
}

impl SettingChange {
    fn apply_to(&self, settings: &mut Settings) {
        match self {
            Self::Theme(theme) => settings.theme = *theme,
            Self::Language(language) => settings.language = language.clone(),
            Self::SidebarWidth(width) => settings.sidebar_width = *width,
            Self::SidebarHidden(is_hidden) => settings.sidebar_is_hidden = *is_hidden,
            Self::ChangedFiles(layout) => settings.changed_files = *layout,
            Self::MenuOrder(order) => settings.menu_order.arrange(*order),
            Self::DevToolsHeight(height) => settings.dev_tools_height = *height,
            Self::DevToolsTab(tab) => settings.dev_tools_tab = *tab,
            Self::HistoryLimits(limits) => {
                settings.history = *limits;
                settings.history_limits_need_an_answer = false;
            }
            Self::WindowPlace(place) => settings.window = Some(*place),
            Self::WorkspaceOpened { root, at } => settings.remember_workspace(root.clone(), *at),
            Self::WorkspaceForgotten(root) => settings.forget_workspace(root),
        }
    }

    fn is_undone_by(&self, later: &Self) -> bool {
        match (self, later) {
            (Self::WorkspaceOpened { root, .. } | Self::WorkspaceForgotten(root), later) => {
                match later {
                    Self::WorkspaceOpened { root: later, .. } | Self::WorkspaceForgotten(later) => {
                        root == later
                    }
                    _ => false,
                }
            }
            _ => discriminant(self) == discriminant(later),
        }
    }
}

fn with_changes(mut settings: Settings, changes: &[(u64, SettingChange)]) -> Settings {
    for (_, change) in changes {
        change.apply_to(&mut settings);
    }
    settings
}

fn with_limits_in_doubt(settings: Settings) -> Settings {
    Settings {
        history_limits_need_an_answer: true,
        ..settings
    }
}

impl SettingsBook {
    pub fn read(store: Arc<dyn AppStore>) -> Self {
        let book = Self {
            store,
            writing: Mutex::new(()),
            page: Mutex::new(Page {
                settings: Settings::default(),
                trouble: None,
                waiting: Vec::new(),
                last_change: 0,
            }),
        };
        book.read_again();
        book
    }

    pub fn read_again(&self) {
        let _writing = lock(&self.writing);
        let read = self.store.load_settings();
        let mut page = lock(&self.page);
        let (settings, trouble) = match read {
            Ok(settings) => (settings, None),
            Err(error) => (with_limits_in_doubt(page.settings.clone()), Some(error)),
        };
        page.settings = with_changes(settings, &page.waiting);
        page.trouble = trouble;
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
        change.apply_to(&mut page.settings);
        page.waiting
            .retain(|(_, before)| !before.is_undone_by(&change));
        page.last_change += 1;
        let number = page.last_change;
        page.waiting.push((number, change));
    }

    pub fn is_written(&self) -> bool {
        lock(&self.page).waiting.is_empty()
    }

    pub fn write(&self) -> Result<(), AppStoreError> {
        let _writing = lock(&self.writing);
        let (shown, waiting, last_change) = {
            let page = lock(&self.page);
            (
                page.settings.clone(),
                page.waiting.clone(),
                page.last_change,
            )
        };
        if waiting.is_empty() {
            return Ok(());
        }
        let written = self.store.update_settings(&|on_disk| {
            let before = on_disk.unwrap_or_else(|| with_limits_in_doubt(shown.clone()));
            with_changes(before, &waiting)
        });
        let written = written.inspect_err(|error| {
            if error.is_newer_format() {
                lock(&self.page).trouble = Some(error.clone());
            }
        })?;
        let mut page = lock(&self.page);
        page.waiting.retain(|(number, _)| *number > last_change);
        page.settings = with_changes(written, &page.waiting);
        page.trouble = None;
        Ok(())
    }
}
