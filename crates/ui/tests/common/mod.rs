#![allow(dead_code)]

pub mod shop;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::test_support::texts;
use gpui_kit::prelude::*;
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    App, Bounds, ElementId, Entity, Global, Point, TestAppContext, VisualTestContext, WindowBounds,
    WindowOptions, px, size,
};
use pirap_application::ports::{AppStore as _, EditorError};
use pirap_application::testing::{
    CountingIds, LineCodec, ManualClock, MemoryApp, MemoryDocuments, MemoryFiles, MemoryGit,
    MemoryWorkspace, MemoryWorkspaces, RecordingClipboard, RecordingEditor,
};
use pirap_application::{App as Pirap, AppPorts};
use pirap_domain::{Settings, Timestamp, WorkspaceRoot};
use pirap_ui::desk::{Backend, Desk};
use pirap_ui::model::{Command, Menu, Outbox};
use pirap_ui::shell::Shell;
use pirap_ui::text::{TimeZone, set_time_zone};
use pirap_ui::window::prepare;

use pirap_ui::dev::states::show;
pub use pirap_ui::dev::states::{NOW, root};

pub struct Fakes {
    pub app: Arc<MemoryApp>,
    pub workspaces: Arc<MemoryWorkspaces>,
    pub editor: Arc<RecordingEditor>,
    pub clock: Arc<ManualClock>,
    pub files: Arc<MemoryFiles>,
    pub clipboard: Arc<RecordingClipboard>,
}

impl Default for Fakes {
    fn default() -> Self {
        Self {
            app: Arc::new(MemoryApp::default()),
            workspaces: Arc::new(MemoryWorkspaces::default()),
            editor: Arc::new(RecordingEditor::default()),
            clock: Arc::new(ManualClock::at(Timestamp::from_millis(NOW))),
            files: Arc::new(MemoryFiles::default()),
            clipboard: Arc::new(RecordingClipboard::default()),
        }
    }
}

impl Fakes {
    pub fn with(settings: Settings) -> Self {
        Self {
            app: Arc::new(MemoryApp::with(settings)),
            ..Self::default()
        }
    }

    pub fn that_cannot_open_an_editor(error: EditorError) -> Self {
        Self {
            editor: Arc::new(RecordingEditor::that_fails(error)),
            ..Self::default()
        }
    }

    pub fn add_workspace(&self, path: &str) -> WorkspaceRoot {
        let root = root(path);
        let workspace =
            MemoryWorkspace::new(MemoryDocuments::default(), MemoryGit::without_repository());
        self.workspaces.add(root.clone(), workspace);
        root
    }

    pub fn save(&self, settings: &Settings) {
        self.app
            .save_settings(settings)
            .expect("the memory store always saves");
    }

    pub fn is_broken(&self) -> bool {
        self.app.load_settings().is_err()
    }

    pub fn saved(&self) -> Settings {
        self.app
            .load_settings()
            .expect("the memory store loads what was saved")
    }

    pub fn backend(&self) -> Backend {
        let app = Pirap::start(AppPorts {
            workspaces: self.workspaces.clone(),
            store: self.app.clone(),
            clock: self.clock.clone(),
            ids: Arc::new(CountingIds::default()),
            editor: self.editor.clone(),
            codec: Arc::new(LineCodec),
            files: self.files.clone(),
        });
        Backend {
            app: Arc::new(app),
            clock: self.clock.clone(),
            clipboard: self.clipboard.clone(),
            settings_file: PathBuf::from("/data/settings.yaml"),
            licences: None,
            version: "0.1.0".into(),
        }
    }
}

struct Started;

impl Global for Started {}

pub fn start(cx: &mut App) {
    if !cx.has_global::<Started>() {
        prepare(cx);
        set_time_zone(TimeZone::UTC, cx);
        cx.set_global(Started);
    }
}

const FRAMES_AT_MOST: usize = 5;

pub struct Opened<'a> {
    pub desk: Entity<Desk>,
    pub shell: Entity<Shell>,
    pub cx: &'a mut VisualTestContext,
}

pub fn open<'a>(fakes: &Fakes, settings: Settings, cx: &'a mut TestAppContext) -> Opened<'a> {
    fakes.save(&settings);
    open_as_saved(fakes, cx)
}

pub fn open_as_saved<'a>(fakes: &Fakes, cx: &'a mut TestAppContext) -> Opened<'a> {
    cx.update(start);
    let backend = fakes.backend();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            Point::default(),
            size(px(1280.), px(800.)),
        ))),
        ..WindowOptions::default()
    };
    let opening = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Desk::new(backend, window, cx))
        })
    });
    cx.run_until_parked();
    let (window, desk) = cx
        .foreground_executor()
        .block_test(opening)
        .expect("a test window opens");
    let cx = VisualTestContext::from_window(window, cx).into_mut();
    cx.run_until_parked();
    let shell = desk.read_with(cx, |desk, _| desk.shell.clone());
    let mut app = Opened { desk, shell, cx };
    app.cx.update(|window, _| window.activate_window());
    app.settle();
    app
}

impl Opened<'_> {
    pub fn click(&mut self, id: impl Into<ElementId>) {
        self.cx.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    pub fn send(&mut self, command: Command) {
        let outbox = self
            .shell
            .read_with(self.cx, |shell, _| shell.outbox.clone());
        self.cx.update(|_, cx| outbox.send(command, cx));
        self.settle();
    }

    pub fn write_value(&mut self, row: usize, value: &str) {
        self.click(("variable-value", row));
        self.replace(value);
        self.press("enter");
    }

    pub fn clipboard(&mut self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|item| item.text())
    }

    pub fn press(&mut self, key: &str) {
        self.cx.update(|window, cx| window.press(key, cx));
        self.settle();
    }

    pub fn write(&mut self, text: &str) {
        self.cx.update(|window, cx| window.input(text, cx));
        self.settle();
    }

    pub fn replace(&mut self, text: &str) {
        self.press("cmd-a");
        self.write(text);
    }

    pub fn pick(&mut self, dropdown: &'static str, choice: usize) {
        self.click(dropdown);
        self.click(("choice", choice));
    }

    pub fn settle(&mut self) {
        for _ in 0..FRAMES_AT_MOST {
            self.cx.run_until_parked();
            let waiting = self.cx.update(|window, cx| {
                window.render_frame(cx);
                window.simulate_next_frame(cx)
            });
            if waiting == 0 {
                break;
            }
        }
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
    }

    pub fn find(&mut self, id: impl Into<ElementId>) -> ElementSnapshot {
        self.cx.update(|window, _| window.find(id))
    }

    pub fn has(&mut self, id: impl Into<ElementId>) -> bool {
        self.cx.update(|window, _| window.try_find(id).is_some())
    }

    pub fn is_focused(&mut self, id: impl Into<ElementId>) -> bool {
        self.find(id).focused() == Some(true)
    }

    pub fn label(&mut self, id: impl Into<ElementId>) -> String {
        self.find(id).label().unwrap_or_default().to_owned()
    }

    pub fn texts(&mut self) -> Vec<String> {
        self.cx.update(|window, _| {
            texts(window)
                .iter()
                .filter(|text| text.visible())
                .map(|text| text.text().to_owned())
                .collect()
        })
    }

    pub fn labels(&mut self) -> Vec<String> {
        self.cx.update(|window, _| {
            window
                .elements()
                .iter()
                .filter_map(|element| element.label().map(str::to_owned))
                .collect()
        })
    }

    pub fn placeholders(&mut self) -> Vec<String> {
        self.cx.update(|window, _| {
            window
                .elements()
                .iter()
                .filter_map(|element| element.placeholder().map(str::to_owned))
                .collect()
        })
    }

    pub fn says(&mut self, text: &str) -> bool {
        self.texts().iter().any(|shown| shown == text)
    }

    pub fn show(&mut self, state: &str) {
        let shell = self.shell.clone();
        let is_known = self
            .cx
            .update(|window, cx| shell.update(cx, |shell, cx| show(shell, state, window, cx)));
        assert!(is_known, "there is no state {state}");
        self.settle();
    }

    pub fn menu(&mut self) -> Menu {
        self.shell.read_with(self.cx, |shell, _| shell.menu())
    }

    pub fn sent(&mut self) -> Sent {
        let outbox = self
            .shell
            .read_with(self.cx, |shell, _| shell.outbox.clone());
        commands(&outbox, self.cx)
    }

    pub fn close(self) {
        self.cx.update(|window, _| window.remove_window());
        self.cx.run_until_parked();
    }
}

pub fn commands(outbox: &Outbox, cx: &mut VisualTestContext) -> Sent {
    let sent = Sent::default();
    let log = sent.0.clone();
    cx.update(|_, cx| {
        cx.subscribe(outbox.requests(), move |_, command: &Command, _| {
            log.borrow_mut().push(command.clone());
        })
        .detach();
    });
    sent
}

#[derive(Clone, Default)]
pub struct Sent(std::rc::Rc<std::cell::RefCell<Vec<Command>>>);

impl Sent {
    pub fn take(&self) -> Vec<Command> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

pub fn thai(text: &str) -> bool {
    text.chars()
        .any(|letter| ('\u{0e00}'..='\u{0e7f}').contains(&letter))
}
