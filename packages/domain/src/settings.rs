use std::num::NonZeroU32;
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::document::Extra;
use crate::menu_order::SavedMenuOrder;
use crate::state::WorkspaceRoot;
use crate::text::text_value;
use crate::time::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilesLayout {
    #[default]
    List,
    Tree,
}

impl FilesLayout {
    fn is_list(&self) -> bool {
        *self == Self::List
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a language code looks like en or pt-BR")]
pub struct LanguageError;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LanguageCode(String);

text_value!(LanguageCode, LanguageError);

impl LanguageCode {
    pub fn parse(raw: &str) -> Result<Self, LanguageError> {
        let is_code = (2..=16).contains(&raw.len())
            && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && raw.starts_with(|c: char| c.is_ascii_lowercase());
        if is_code {
            Ok(Self(raw.to_owned()))
        } else {
            Err(LanguageError)
        }
    }

    pub fn english() -> Self {
        Self("en".to_owned())
    }
}

impl Default for LanguageCode {
    fn default() -> Self {
        Self::english()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
pub struct SidebarWidth(u16);

impl SidebarWidth {
    pub const MIN: Self = Self(180);
    pub const MAX: Self = Self(420);
    pub const DEFAULT: Self = Self(238);

    pub fn clamped(pixels: u16) -> Self {
        Self(pixels.clamp(Self::MIN.0, Self::MAX.0))
    }

    pub const fn pixels(self) -> u16 {
        self.0
    }
}

impl Default for SidebarWidth {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl From<u16> for SidebarWidth {
    fn from(pixels: u16) -> Self {
        Self::clamped(pixels)
    }
}

impl From<SidebarWidth> for u16 {
    fn from(width: SidebarWidth) -> Self {
        width.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
pub struct DevToolsHeight(u16);

impl DevToolsHeight {
    pub const MIN: Self = Self(140);
    pub const MAX: Self = Self(520);
    pub const DEFAULT: Self = Self(280);

    pub fn clamped(pixels: u16) -> Self {
        Self(pixels.clamp(Self::MIN.0, Self::MAX.0))
    }

    pub const fn pixels(self) -> u16 {
        self.0
    }

    fn is_default(&self) -> bool {
        *self == Self::DEFAULT
    }
}

impl Default for DevToolsHeight {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl From<u16> for DevToolsHeight {
    fn from(pixels: u16) -> Self {
        Self::clamped(pixels)
    }
}

impl From<DevToolsHeight> for u16 {
    fn from(height: DevToolsHeight) -> Self {
        height.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DevToolsTab {
    #[default]
    Console,
    Network,
    Performance,
}

impl DevToolsTab {
    fn is_console(&self) -> bool {
        *self == Self::Console
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LimitError {
    #[error("history is kept from 1 to 3650 days")]
    Days,
    #[error("history is kept from 10 to 10000 MB")]
    Megabytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryLimits {
    pub days: NonZeroU32,
    pub megabytes: NonZeroU32,
}

impl HistoryLimits {
    const DEFAULT_DAYS: NonZeroU32 = NonZeroU32::new(90).expect("90 is not zero");
    const DEFAULT_MEGABYTES: NonZeroU32 = NonZeroU32::new(500).expect("500 is not zero");
    const BYTES_IN_A_MEGABYTE: u64 = 1_000_000;

    pub const DAYS: RangeInclusive<NonZeroU32> =
        NonZeroU32::MIN..=NonZeroU32::new(3650).expect("3650 is not zero");
    pub const MEGABYTES: RangeInclusive<NonZeroU32> = NonZeroU32::new(10).expect("10 is not zero")
        ..=NonZeroU32::new(10_000).expect("10000 is not zero");

    pub fn clamped(self) -> Self {
        Self {
            days: self.days.clamp(*Self::DAYS.start(), *Self::DAYS.end()),
            megabytes: self
                .megabytes
                .clamp(*Self::MEGABYTES.start(), *Self::MEGABYTES.end()),
        }
    }

    pub fn checked(days: u32, megabytes: u32) -> Result<Self, LimitError> {
        let within = |value: u32, range: RangeInclusive<NonZeroU32>| {
            NonZeroU32::new(value).filter(|value| range.contains(value))
        };
        Ok(Self {
            days: within(days, Self::DAYS).ok_or(LimitError::Days)?,
            megabytes: within(megabytes, Self::MEGABYTES).ok_or(LimitError::Megabytes)?,
        })
    }

    pub fn oldest_kept(self, now: Timestamp) -> Timestamp {
        now.days_before(self.days.get())
    }

    pub fn max_bytes(self) -> u64 {
        u64::from(self.megabytes.get()) * Self::BYTES_IN_A_MEGABYTE
    }
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            days: Self::DEFAULT_DAYS,
            megabytes: Self::DEFAULT_MEGABYTES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentWorkspace {
    pub root: WorkspaceRoot,
    pub opened_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlace {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub language: LanguageCode,
    pub sidebar_width: SidebarWidth,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sidebar_is_hidden: bool,
    #[serde(skip_serializing_if = "FilesLayout::is_list")]
    pub changed_files: FilesLayout,
    #[serde(skip_serializing_if = "SavedMenuOrder::is_first")]
    pub menu_order: SavedMenuOrder,
    #[serde(skip_serializing_if = "DevToolsHeight::is_default")]
    pub dev_tools_height: DevToolsHeight,
    #[serde(skip_serializing_if = "DevToolsTab::is_console")]
    pub dev_tools_tab: DevToolsTab,
    pub history: HistoryLimits,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub history_limits_need_an_answer: bool,
    pub recent_workspaces: Vec<RecentWorkspace>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPlace>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Settings {
    pub const MAX_RECENT: usize = 20;

    pub fn remember_workspace(&mut self, root: WorkspaceRoot, opened_at: Timestamp) {
        self.forget_workspace(&root);
        self.recent_workspaces
            .insert(0, RecentWorkspace { root, opened_at });
        self.recent_workspaces.truncate(Self::MAX_RECENT);
    }

    pub fn forget_workspace(&mut self, root: &WorkspaceRoot) {
        self.recent_workspaces.retain(|recent| recent.root != *root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_order::RailMenu;

    fn root(name: &str) -> WorkspaceRoot {
        WorkspaceRoot::new(format!("/work/{name}")).unwrap()
    }

    #[test]
    fn a_first_start_has_the_defaults_of_the_plan() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.language.as_str(), "en");
        assert_eq!(settings.theme, Theme::Light);
        assert_eq!(settings.sidebar_width.pixels(), 238);
        assert_eq!(settings.history.max_bytes(), 500_000_000);
        let day = 24 * 60 * 60 * 1000;
        assert_eq!(
            settings
                .history
                .oldest_kept(Timestamp::from_millis(100 * day)),
            Timestamp::from_millis(10 * day)
        );
    }

    #[test]
    fn a_limit_outside_the_range_is_brought_back() {
        for (days, megabytes, kept) in [
            (1, 10, (1, 10)),
            (3650, 10_000, (3650, 10_000)),
            (3651, 10_001, (3650, 10_000)),
            (90, 1, (90, 10)),
        ] {
            let limits = HistoryLimits {
                days: NonZeroU32::new(days).unwrap(),
                megabytes: NonZeroU32::new(megabytes).unwrap(),
            }
            .clamped();
            assert_eq!((limits.days.get(), limits.megabytes.get()), kept);
        }
    }

    #[test]
    fn a_limit_outside_its_range_is_refused() {
        for (days, megabytes) in [(1, 10), (3650, 10_000), (90, 500)] {
            let limits = HistoryLimits::checked(days, megabytes).unwrap();
            assert_eq!(
                (limits.days.get(), limits.megabytes.get()),
                (days, megabytes)
            );
        }
        for days in [0, 3651] {
            assert_eq!(HistoryLimits::checked(days, 500), Err(LimitError::Days));
        }
        for megabytes in [0, 9, 10_001] {
            let refused = HistoryLimits::checked(90, megabytes);
            assert_eq!(refused, Err(LimitError::Megabytes));
        }
    }

    #[test]
    fn a_width_outside_the_limits_is_brought_back() {
        for (raw, kept) in [(0, 180), (180, 180), (301, 301), (420, 420), (9999, 420)] {
            let width: SidebarWidth = serde_json::from_str(&raw.to_string()).unwrap();
            assert_eq!(width.pixels(), kept);
        }
    }

    #[test]
    fn the_height_of_the_developer_panel_stays_within_its_limits() {
        for (raw, kept) in [(0, 140), (140, 140), (301, 301), (520, 520), (9999, 520)] {
            let height: DevToolsHeight = serde_json::from_str(&raw.to_string()).unwrap();
            assert_eq!(height.pixels(), kept);
        }
    }

    #[test]
    fn the_developer_panel_keeps_its_height_and_tab_and_never_that_it_was_open() {
        let mut settings = Settings::default();
        assert_eq!(settings.dev_tools_height.pixels(), 280);
        assert_eq!(settings.dev_tools_tab, DevToolsTab::Console);
        let text = serde_json::to_string(&settings).unwrap();
        assert!(!text.contains("dev_tools"));
        settings.dev_tools_height = DevToolsHeight::clamped(400);
        settings.dev_tools_tab = DevToolsTab::Network;
        let text = serde_json::to_string(&settings).unwrap();
        assert!(
            text.contains(r#""dev_tools_height":400,"dev_tools_tab":"network""#),
            "{text}"
        );
        assert_eq!(text.matches("dev_tools").count(), 2);
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn a_settings_file_from_before_the_performance_tab_still_opens() {
        let older: Settings = serde_json::from_str(r#"{"dev_tools_tab":"network"}"#).unwrap();
        assert_eq!(older.dev_tools_tab, DevToolsTab::Network);
        let oldest: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(oldest.dev_tools_tab, DevToolsTab::Console);
        let chosen: Settings = serde_json::from_str(r#"{"dev_tools_tab":"performance"}"#).unwrap();
        assert_eq!(chosen.dev_tools_tab, DevToolsTab::Performance);
    }

    #[test]
    fn a_setting_of_a_newer_app_survives() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"theme":"dark","mcp_port":7472}"#).unwrap();
        settings.language = LanguageCode::parse("th").unwrap();
        let text = serde_json::to_string(&settings).unwrap();
        assert!(text.contains(r#""mcp_port":7472"#));
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn the_place_of_the_window_is_kept_once_it_is_known() {
        let mut settings = Settings::default();
        let text = serde_json::to_string(&settings).unwrap();
        assert!(!text.contains("window"));
        settings.window = Some(WindowPlace {
            x: -1200,
            y: 40,
            width: 1280,
            height: 800,
        });
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn the_layout_of_the_changed_files_is_a_list_until_the_user_picks_a_tree() {
        let mut settings = Settings::default();
        assert_eq!(settings.changed_files, FilesLayout::List);
        let text = serde_json::to_string(&settings).unwrap();
        assert!(!text.contains("changed_files"));
        settings.changed_files = FilesLayout::Tree;
        let text = serde_json::to_string(&settings).unwrap();
        assert!(text.contains(r#""changed_files":"tree""#));
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn the_order_of_the_menus_is_written_once_the_user_changes_it() {
        let mut settings = Settings::default();
        let text = serde_json::to_string(&settings).unwrap();
        assert!(!text.contains("menu_order"));
        let moved = settings.menu_order.menus().moved(RailMenu::Git, 0);
        settings.menu_order.arrange(moved);
        let text = serde_json::to_string(&settings).unwrap();
        assert!(text.contains(r#""menu_order":["git","request""#));
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn a_menu_of_a_newer_app_keeps_its_place() {
        let written = r#""menu_order":["git","teams","mcp","request","flows","nfts","load_test","history","environment","later"]"#;
        let text = format!(r#"{{"theme":"dark",{written}}}"#);
        let mut settings: Settings = serde_json::from_str(&text).unwrap();
        settings.theme = Theme::Light;
        let text = serde_json::to_string(&settings).unwrap();
        assert!(text.contains(written), "{text}");
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn a_language_code_cannot_be_a_path() {
        for raw in ["", "e", "../en", "EN", "en/th", "en.json"] {
            assert_eq!(LanguageCode::parse(raw), Err(LanguageError));
        }
        assert!(LanguageCode::parse("pt-BR").is_ok());
    }

    #[test]
    fn the_newest_workspace_is_first_and_listed_once() {
        let mut settings = Settings::default();
        for (index, name) in ["a", "b", "a"].into_iter().enumerate() {
            let at = Timestamp::from_millis(i64::try_from(index).unwrap());
            settings.remember_workspace(root(name), at);
        }
        let names: Vec<String> = settings
            .recent_workspaces
            .iter()
            .map(|recent| recent.root.folder_name())
            .collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(settings.recent_workspaces[0].opened_at.as_millis(), 2);
        for index in 0..30 {
            settings.remember_workspace(root(&index.to_string()), Timestamp::default());
        }
        assert_eq!(settings.recent_workspaces.len(), Settings::MAX_RECENT);
        settings.forget_workspace(&root("29"));
        assert_eq!(settings.recent_workspaces[0].root, root("28"));
    }
}
