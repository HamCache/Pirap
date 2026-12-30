use glass_lab::glass::Material;
use glass_lab::lab::{Lab, Page};
use glass_lab::tokens::Scheme;
use gpui_kit::component::input::EditorState;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, ElementId, Entity, TestAppContext, px, size};

struct Fixture {
    window: AnyWindowHandle,
    editor: Entity<EditorState>,
    field: ElementId,
}

impl Fixture {
    fn new(cx: &mut TestAppContext) -> Self {
        cx.update(gpui_kit::init);
        let mut lab = None;
        let window = cx.open_window(size(px(1_280.), px(800.)), |window, cx| {
            let view =
                cx.new(|cx| Lab::new(Scheme::Dark, Material::Blur, Page::Request, window, cx));
            lab = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let lab = lab.expect("the window builds its view at once");
        let editor = lab.read_with(cx, |lab, _| lab.editor.clone());
        let field = ("input", editor.entity_id()).into();
        let fixture = Self {
            window: window.into(),
            editor,
            field,
        };
        cx.update_window(fixture.window, |_, window, cx| {
            window.activate_window();
            window.render_frame(cx);
            window.click(fixture.field.clone(), cx);
            window.press("cmd-a", cx);
            window.press("backspace", cx);
        })
        .expect("the window is open");
        fixture.settle(cx);
        assert_eq!(fixture.text(cx), "");
        fixture
    }

    fn settle(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        cx.update_window(self.window, |_, window, cx| window.render_frame(cx))
            .expect("the window is open");
        cx.run_until_parked();
    }

    fn input(&self, text: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| window.input(text, cx))
            .expect("the window is open");
        self.settle(cx);
    }

    fn press(&self, key: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, cx| window.press(key, cx))
            .expect("the window is open");
        self.settle(cx);
    }

    fn text(&self, cx: &mut TestAppContext) -> String {
        self.editor
            .read_with(cx, |state, _| state.value().to_string())
    }

    fn menu_is_open(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window, |_, window, _| {
            window
                .try_find("completion-menu")
                .is_some_and(|menu| menu.visible())
        })
        .expect("the window is open")
    }
}

#[gpui_kit::test]
fn typing_pm_res_opens_the_list_and_the_keyboard_picks_from_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    assert!(!fixture.menu_is_open(cx));
    fixture.input("pm.res", cx);
    assert!(fixture.menu_is_open(cx));
    fixture.press("down", cx);
    fixture.press("down", cx);
    fixture.press("enter", cx);
    assert_eq!(fixture.text(cx), "pm.response.code");
    assert!(!fixture.menu_is_open(cx));
}

#[gpui_kit::test]
fn escape_closes_the_list_and_keeps_the_text(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.input("pm.res", cx);
    fixture.press("escape", cx);
    assert!(!fixture.menu_is_open(cx));
    assert_eq!(fixture.text(cx), "pm.res");
}

#[gpui_kit::test]
fn thai_vowels_and_tone_marks_survive_typing_and_undo(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let line = "// ที่นี่มีน้ำผึ้ง กำลังซื้อ เก๋ไก๋ ฤๅษี";
    fixture.input(line, cx);
    assert_eq!(fixture.text(cx), line);

    fixture.press("backspace", cx);
    assert_eq!(fixture.text(cx), "// ที่นี่มีน้ำผึ้ง กำลังซื้อ เก๋ไก๋ ฤๅ");

    fixture.press("cmd-z", cx);
    assert_eq!(fixture.text(cx), line);
}

#[gpui_kit::test]
fn backspace_removes_a_thai_letter_with_its_marks(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.input("// ที่", cx);
    fixture.press("backspace", cx);
    assert_eq!(fixture.text(cx), "// ");
}

#[gpui_kit::test]
fn completion_still_works_after_thai_text_on_the_same_line(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    fixture.input("\"น้ำ\"; pm.res", cx);
    assert!(fixture.menu_is_open(cx));
    fixture.press("down", cx);
    fixture.press("down", cx);
    fixture.press("enter", cx);
    assert!(
        fixture.text(cx).ends_with("; pm.response.code"),
        "{}",
        fixture.text(cx)
    );
    assert!(fixture.text(cx).contains("น้ำ"));
}
