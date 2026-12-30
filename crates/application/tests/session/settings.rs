use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pirap_application::ports::{AppStore, AppStoreError, SettingsProblem};
use pirap_application::testing::MemoryApp;
use pirap_application::{SettingChange, SettingsBook};
use pirap_domain::{ContentHash, Settings, SidebarWidth, Theme, WorkspaceRoot};

use crate::lab::Lab;

#[derive(Default)]
struct BrokenThenGood {
    is_broken: Mutex<bool>,
    saved: Mutex<Vec<Settings>>,
}

impl AppStore for BrokenThenGood {
    fn load_settings(&self) -> Result<Settings, AppStoreError> {
        if *self.is_broken.lock().unwrap() {
            Err(AppStoreError::BrokenSettings {
                path: PathBuf::from("settings.yaml"),
                problem: SettingsProblem::Unreadable { line: Some(3) },
            })
        } else {
            Ok(Settings {
                theme: Theme::Dark,
                ..Settings::default()
            })
        }
    }

    fn save_settings(&self, settings: &Settings) -> Result<(), AppStoreError> {
        self.saved.lock().unwrap().push(settings.clone());
        Ok(())
    }

    fn values_that_are_not_secret(
        &self,
        _: &WorkspaceRoot,
    ) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        Ok(BTreeSet::new())
    }

    fn remember_not_secret(&self, _: &WorkspaceRoot, _: ContentHash) -> Result<(), AppStoreError> {
        Ok(())
    }
}

#[test]
fn a_change_is_seen_at_once_and_written_once() {
    let store = Arc::new(BrokenThenGood::default());
    let book = SettingsBook::read(store.clone());
    assert_eq!(book.current().theme, Theme::Dark);
    book.change(SettingChange::Theme(Theme::Light));
    book.change(SettingChange::SidebarWidth(SidebarWidth::clamped(300)));
    assert_eq!(book.current().theme, Theme::Light);
    assert!(store.saved.lock().unwrap().is_empty());
    book.write().unwrap();
    book.write().unwrap();
    let saved = store.saved.lock().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].sidebar_width.pixels(), 300);
}

#[test]
fn a_broken_settings_file_gives_defaults_and_no_limits() {
    let store = Arc::new(BrokenThenGood::default());
    *store.is_broken.lock().unwrap() = true;
    let book = SettingsBook::read(store.clone());
    assert_eq!(book.current(), Settings::default());
    assert!(book.trouble().is_some());
    assert_eq!(book.history_limits(), None);
    *store.is_broken.lock().unwrap() = false;
    book.read_again();
    assert_eq!(book.trouble(), None);
    assert_eq!(book.current().theme, Theme::Dark);
    assert!(book.history_limits().is_some());
}

#[test]
fn opening_a_workspace_remembers_it_and_leaves_a_broken_file_alone() {
    let lab = Lab::with_store(Arc::new(MemoryApp::default()), []);
    lab.open();
    assert_eq!(lab.app.settings().current().recent_workspaces.len(), 1);
    lab.app.forget_workspace(&lab.root).unwrap();
    assert!(lab.app.settings().current().recent_workspaces.is_empty());

    let store = Arc::new(BrokenThenGood::default());
    *store.is_broken.lock().unwrap() = true;
    let mut ports = lab.ports.clone();
    ports.store = store.clone();
    let app = pirap_application::App::start(ports);
    app.open(&lab.root, Arc::new(|_| {})).unwrap();
    assert!(store.saved.lock().unwrap().is_empty());
}
