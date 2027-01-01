use std::path::PathBuf;

use gpui_kit::SharedString;
use pirap_domain::{FormatVersion, HistoryLimits, LanguageCode, SidebarWidth, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    General,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stored {
    pub entries: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokenSettings {
    Invalid { line: Option<usize> },
    NewerFormat(FormatVersion),
    NoPermission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clearing {
    OlderThanDays(u32),
    Everything,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitChange {
    pub limits: HistoryLimits,
    pub removes: Stored,
}

#[derive(Debug, Clone)]
pub struct SettingsModel {
    pub language: LanguageCode,
    pub theme: Theme,
    pub sidebar_width: SidebarWidth,
    pub limits: HistoryLimits,
    pub limits_need_an_answer: bool,
    pub file: PathBuf,
    pub version: SharedString,
    pub licences: Option<PathBuf>,
    pub broken: Option<BrokenSettings>,
    pub is_saved: bool,
    pub save_failed: bool,
    pub workspace: Option<SharedString>,
    pub stored: Option<Stored>,
    pub is_unread: bool,
    pub clearing: Clearing,
    pub clears: Option<Stored>,
    pub lower: Option<LimitChange>,
    pub cleared: Option<Stored>,
}

impl Default for SettingsModel {
    fn default() -> Self {
        Self {
            language: LanguageCode::default(),
            theme: Theme::default(),
            sidebar_width: SidebarWidth::default(),
            limits: HistoryLimits::default(),
            limits_need_an_answer: false,
            file: PathBuf::new(),
            version: SharedString::default(),
            licences: None,
            broken: None,
            is_saved: false,
            save_failed: false,
            workspace: None,
            stored: None,
            is_unread: false,
            clearing: Clearing::OlderThanDays(30),
            clears: None,
            lower: None,
            cleared: None,
        }
    }
}
