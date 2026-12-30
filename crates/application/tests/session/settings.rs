use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use pirap_application::ports::{AppStore, AppStoreError, SettingsProblem};
use pirap_application::session::{Notice, SessionError};
use pirap_application::testing::MemoryApp;
use pirap_application::{App, LimitChange, SettingChange, SettingsBook};
use pirap_domain::{
    Actor, ContentHash, Event, HistoryLimits, Settings, SidebarWidth, Theme, Timestamp, WindowPlace,
    WorkspaceRoot,
};

use crate::lab::{Lab, dev, environment};

const DAY: i64 = 24 * 60 * 60 * 1000;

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

    fn confirmed_sources(&self, _: &WorkspaceRoot) -> Result<BTreeSet<ContentHash>, AppStoreError> {
        Ok(BTreeSet::new())
    }

    fn confirm_source(&self, _: &WorkspaceRoot, _: ContentHash) -> Result<(), AppStoreError> {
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
    let place = WindowPlace {
        x: 10,
        y: 20,
        width: 1200,
        height: 700,
    };
    book.change(SettingChange::WindowPlace(place));
    assert_eq!(book.current().window, Some(place));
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
    assert_eq!(book.current().recent_workspaces, []);
    assert_eq!(book.current().history, HistoryLimits::default());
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
    let app = App::start(ports);
    app.open(&lab.root, Arc::new(|_| {})).unwrap();
    assert!(store.saved.lock().unwrap().is_empty());
}

#[test]
fn a_rewrite_of_broken_settings_prunes_nothing_until_the_user_sets_the_limits() {
    let store = Arc::new(MemoryApp::default());
    let lab = Lab::with_store(store.clone(), [(dev(), environment(&[]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    drop(session);
    lab.clock.advance_millis(200 * DAY);
    store.break_the_settings();

    let app = App::start(lab.ports.clone());
    app.settings().change(SettingChange::Theme(Theme::Dark));
    app.settings().write().unwrap();
    assert_eq!(app.settings().trouble(), None);
    let is_kept = || lab.events().len() == 1;
    for app in [app, App::start(lab.ports.clone())] {
        assert_eq!(app.settings().current().theme, Theme::Dark);
        let session = app.open(&lab.root, Arc::new(|_| {})).unwrap();
        session.do_regular_work().unwrap();
        assert_eq!(app.settings().history_limits(), None);
        assert!(is_kept(), "nobody chose these limits");
    }

    let app = App::start(lab.ports.clone());
    let session = app.open(&lab.root, Arc::new(|_| {})).unwrap();
    let limits = HistoryLimits::default();
    let confirm = |is_confirmed| {
        app.change_history_limits(limits, Some(&session), is_confirmed)
            .unwrap()
    };
    assert!(matches!(confirm(false), LimitChange::WouldRemove(_)));
    assert!(is_kept());
    assert_eq!(app.settings().history_limits(), None);
    assert!(matches!(confirm(true), LimitChange::Applied(_)));
    let after = App::start(lab.ports.clone());
    for app in [&app, &after] {
        assert_eq!(app.settings().history_limits(), Some(limits));
    }
}

#[test]
fn settings_that_break_while_the_app_runs_put_the_limits_in_doubt() {
    let theme = || SettingChange::Theme(Theme::Dark);
    let chosen = || SettingChange::HistoryLimits(HistoryLimits::checked(365, 500).unwrap());
    for (changes, are_known) in [(vec![theme()], false), (vec![chosen(), theme()], true)] {
        let store = Arc::new(MemoryApp::default());
        let book = SettingsBook::read(store.clone());
        assert!(book.history_limits().is_some());
        store.break_the_settings();
        for change in changes {
            book.change(change);
        }
        book.write().unwrap();
        assert_eq!(book.history_limits().is_some(), are_known);
        assert_eq!(
            SettingsBook::read(store).history_limits().is_some(),
            are_known
        );
        assert_eq!(book.current().theme, Theme::Dark);
    }

    let store = Arc::new(MemoryApp::default());
    let book = SettingsBook::read(store.clone());
    book.change(chosen());
    book.write().unwrap();
    store.break_the_settings();
    book.change(theme());
    book.write().unwrap();
    assert_eq!(book.history_limits(), None, "an old choice does not count");
}

#[test]
fn a_file_that_can_be_read_again_gives_its_own_limits() {
    let store = Arc::new(BrokenThenGood::default());
    *store.is_broken.lock().unwrap() = true;
    let book = SettingsBook::read(store.clone());
    *store.is_broken.lock().unwrap() = false;
    book.change(SettingChange::Theme(Theme::Light));
    book.write().unwrap();
    assert_eq!(book.trouble(), None);
    assert_eq!(book.history_limits(), Some(HistoryLimits::default()));
}

#[test]
fn a_change_in_one_window_keeps_what_another_one_wrote() {
    let store = Arc::new(MemoryApp::default());
    let (first, second) = (
        SettingsBook::read(store.clone()),
        SettingsBook::read(store.clone()),
    );
    let wide = HistoryLimits::checked(365, 500).unwrap();
    let opened = |path: &str| SettingChange::WorkspaceOpened {
        root: WorkspaceRoot::new(path).unwrap(),
        at: Timestamp::default(),
    };
    for change in [SettingChange::HistoryLimits(wide), opened("/work/a")] {
        first.change(change);
    }
    first.write().unwrap();
    for change in [SettingChange::Theme(Theme::Dark), opened("/work/b")] {
        second.change(change);
    }
    second.write().unwrap();
    let written = store.load_settings().unwrap();
    assert_eq!((written.history, written.theme), (wide, Theme::Dark));
    assert_eq!(written.recent_workspaces.len(), 2);
    assert_eq!(second.current(), written);
}

#[test]
fn pruning_follows_the_limits_that_another_window_wrote() {
    let store = Arc::new(MemoryApp::default());
    let lab = Lab::with_store(store.clone(), [(dev(), environment(&[]))]);
    let session = lab.open();
    session
        .switch_environment(Some(&dev()), &Actor::User)
        .unwrap();
    let other = SettingsBook::read(store);
    let wide = HistoryLimits::checked(365, 500).unwrap();
    other.change(SettingChange::HistoryLimits(wide));
    other.write().unwrap();
    lab.clock.advance_millis(200 * DAY);
    session.do_regular_work().unwrap();
    let is_kept = matches!(lab.events()[..], [(_, Event::EnvironmentSwitched { .. })]);
    assert!(is_kept, "{:?}", lab.events());
}

#[test]
fn a_workspace_opens_when_the_recent_list_cannot_be_written() {
    let store = Arc::new(MemoryApp::default());
    let lab = Lab::with_store(store.clone(), [(dev(), environment(&[]))]);
    store.refuse_writes(true);
    let session = lab.open();
    assert!(session.document(&dev()).is_some());
    let notices = lab.take_notices();
    let is_told = |notice: &Notice| {
        matches!(
            notice,
            Notice::Trouble(SessionError::App(AppStoreError::Permission(_)))
        )
    };
    assert!(notices.iter().any(is_told), "{notices:?}");
    store.refuse_writes(false);
    lab.app.settings().write().unwrap();
    assert_eq!(store.load_settings().unwrap().recent_workspaces.len(), 1);
}
