mod common;

use std::io::ErrorKind;

use common::{Fakes, open};
use pirap_application::ports::EditorError;
use pirap_domain::Settings;
use pirap_ui::shared::Command;

fn enter_and_open_editor(
    fakes: &Fakes,
    path: &str,
    cx: &mut gpui_kit::TestAppContext,
) -> Vec<String> {
    let root = fakes.add_workspace(path);
    let mut app = open(fakes, Settings::default(), cx);
    let outbox = app.shell.read_with(app.cx, |shell, _| shell.outbox.clone());
    app.cx
        .update(|_, cx| outbox.send(Command::OpenWorkspace(root), cx));
    app.settle();
    app.click("branch");
    app.click("open-editor");
    let texts = app.texts();
    app.close();
    texts
}

#[gpui_kit::test]
fn the_editor_gets_the_workspace_folder_and_nothing_else(cx: &mut gpui_kit::TestAppContext) {
    for path in [
        "/work/axum shop",
        "/work/ร้านค้า",
        "/work/-dash",
        "/work/a;b $(c)",
    ] {
        let fakes = Fakes::default();
        let texts = enter_and_open_editor(&fakes, path, cx);
        assert_eq!(fakes.editor.opened(), [common::root(path)]);
        let opening = format!("Opening {path} in VS Code");
        assert!(texts.contains(&opening), "{texts:?}");
    }
}

#[gpui_kit::test]
fn a_missing_editor_is_said_plainly(cx: &mut gpui_kit::TestAppContext) {
    let fakes = Fakes::that_cannot_open_an_editor(EditorError::NotInstalled);
    let texts = enter_and_open_editor(&fakes, "/work/shop", cx);
    assert!(texts.contains(&"VS Code was not found on this Mac".to_owned()));

    let fakes = Fakes::that_cannot_open_an_editor(EditorError::DidNotStart(ErrorKind::BrokenPipe));
    let texts = enter_and_open_editor(&fakes, "/work/shop", cx);
    assert!(texts.contains(&"VS Code did not start".to_owned()));
    assert!(!texts.iter().any(|text| text.contains("pipe")));
}
