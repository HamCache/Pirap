mod common;

use common::start;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestInput, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    Bounds, Context, ElementInputHandler, Entity, Pixels, Point, Subscription, TestAppContext,
    VisualTestContext, Window, WindowBounds, WindowOptions, div, px, size,
};
use pirap_domain::Theme;
use pirap_ui::parts::{EnterKey, TextArea};
use pirap_ui::theme::{Scheme, wear};

struct Form {
    message: Entity<TextareaState>,
    value: Entity<TextareaState>,
    finished: Vec<&'static str>,
    is_disabled: bool,
    _typing: [Subscription; 2],
}

impl Form {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let message = cx.new(|cx| {
            EnterKey::AddsALine
                .text("", window, cx)
                .placeholder("Say what changed")
        });
        let value = cx.new(|cx| EnterKey::Finishes.text("one\r\ntwo", window, cx));
        let typing = [
            cx.subscribe(&message, |form, text, event, cx| {
                if EnterKey::AddsALine.finishes(event, text.read(cx)) {
                    form.finished.push("message");
                }
            }),
            cx.subscribe(&value, |form, text, event, cx| {
                if EnterKey::Finishes.finishes(event, text.read(cx)) {
                    form.finished.push("value");
                }
            }),
        ];
        Self {
            message,
            value,
            finished: Vec::new(),
            is_disabled: false,
            _typing: typing,
        }
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_start()
            .w(px(300.))
            .child(
                TextArea::new("message", "Commit message", &self.message)
                    .disabled(self.is_disabled),
            )
            .child(TextArea::new("value", "Value", &self.value).code())
    }
}

struct Page<'a> {
    form: Entity<Form>,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Page<'_> {
    cx.update(start);
    cx.update(|cx| wear(Scheme::Light, Theme::Light, cx));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            Point::default(),
            size(px(600.), px(500.)),
        ))),
        ..WindowOptions::default()
    };
    let opening = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Form::new(window, cx)))
    });
    cx.run_until_parked();
    let opened = cx.foreground_executor().block_test(opening);
    let (window, form) = opened.expect("a test window opens");
    let cx = VisualTestContext::from_window(window, cx).into_mut();
    cx.update(|window, _| window.activate_window());
    let mut page = Page { form, cx };
    page.settle();
    page
}

impl Page<'_> {
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.render_frame(cx));
    }

    fn click(&mut self, id: &'static str) {
        self.cx.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.cx.update(|window, cx| window.press(key, cx));
        self.settle();
    }

    fn write(&mut self, text: &str) {
        self.cx.update(|window, cx| window.input(text, cx));
        self.settle();
    }

    fn height(&mut self, id: &'static str) -> Pixels {
        let bounds = self.cx.update(|window, _| window.find(id).bounds());
        bounds.size.height
    }

    fn message(&mut self) -> String {
        let form = self.form.clone();
        form.read_with(self.cx, |form, cx| {
            form.message.read(cx).value().to_string()
        })
    }

    fn value(&mut self) -> String {
        let form = self.form.clone();
        form.read_with(self.cx, |form, cx| form.value.read(cx).value().to_string())
    }

    fn finished(&mut self) -> Vec<&'static str> {
        let form = self.form.clone();
        form.update(self.cx, |form, _| std::mem::take(&mut form.finished))
    }
}

#[gpui_kit::test]
fn enter_adds_a_line_and_command_enter_finishes(cx: &mut TestAppContext) {
    let mut page = open(cx);
    page.click("message");
    page.write("feat: a");
    page.press("enter");
    page.write("b");
    page.press("shift-enter");
    page.write("c");
    assert_eq!(page.message(), "feat: a\nb\nc");
    assert!(page.finished().is_empty());
    page.press("cmd-enter");
    assert_eq!(page.message(), "feat: a\nb\nc");
    assert_eq!(page.finished(), ["message"]);
}

#[gpui_kit::test]
fn enter_can_finish_and_shift_enter_adds_a_line(cx: &mut TestAppContext) {
    let mut page = open(cx);
    page.click("value");
    page.press("cmd-down");
    page.press("shift-enter");
    page.write("three");
    assert_eq!(
        page.value(),
        "one\r\ntwo\nthree",
        "the first line ending is kept"
    );
    assert!(page.finished().is_empty());
    page.press("enter");
    page.press("cmd-enter");
    assert_eq!(page.finished(), ["value", "value"]);
    assert_eq!(page.value(), "one\r\ntwo\nthree");
}

#[gpui_kit::test]
fn a_word_that_is_being_composed_is_not_sent(cx: &mut TestAppContext) {
    let mut page = open(cx);
    page.click("message");
    let message = page.form.read_with(page.cx, |form, _| form.message.clone());
    let handler = || ElementInputHandler::new(Bounds::default(), message.clone());
    page.cx.update(|window, cx| {
        TestInput::new(handler(), window).compose_text(None, "ni", Some(2..2), cx);
    });
    page.press("cmd-enter");
    assert!(page.finished().is_empty());
    page.cx
        .update(|window, cx| TestInput::new(handler(), window).commit_text("你", cx));
    page.press("cmd-enter");
    assert_eq!(page.message(), "你");
    assert_eq!(page.finished(), ["message"]);
}

#[gpui_kit::test]
fn the_field_grows_with_its_lines_and_then_scrolls(cx: &mut TestAppContext) {
    let mut page = open(cx);
    assert_eq!(page.height("message"), px(34.));
    page.click("message");
    page.write("1");
    assert_eq!(page.height("message"), px(34.));
    page.press("enter");
    assert_eq!(page.height("message"), px(54.));
    for _ in 0..20 {
        page.press("enter");
    }
    page.write("last");
    assert_eq!(page.height("message"), px(150.));
    let field = page.cx.update(|window, _| window.find("message").bounds());
    let form = page.form.clone();
    let caret = form.read_with(page.cx, |form, cx| {
        let layout = form.message.read(cx).prepaint_caret_geometry();
        layout.expect("the field has the focus").cursor_bounds()
    });
    assert!(caret.bottom() <= field.bottom(), "{caret:?} in {field:?}");
    assert!(caret.top() >= field.top(), "{caret:?} in {field:?}");
}

#[gpui_kit::test]
fn a_long_line_wraps_and_makes_the_field_taller(cx: &mut TestAppContext) {
    let mut page = open(cx);
    page.click("message");
    page.write(&"word ".repeat(20));
    assert!(page.height("message") > px(34.));
    assert!(!page.message().contains('\n'));
}

#[gpui_kit::test]
fn a_disabled_field_takes_no_text(cx: &mut TestAppContext) {
    let mut page = open(cx);
    page.form.update(page.cx, |form, cx| {
        form.is_disabled = true;
        cx.notify();
    });
    page.settle();
    page.click("message");
    page.cx.simulate_input("x");
    page.settle();
    assert!(page.message().is_empty());
}

#[gpui_kit::test]
fn tab_leaves_the_field(cx: &mut TestAppContext) {
    let mut page = open(cx);
    page.click("message");
    page.press("tab");
    page.write("x");
    assert!(page.message().is_empty());
    assert!(page.value().contains('x'));
    page.press("shift-tab");
    page.write("y");
    assert_eq!(page.message(), "y");
    assert!(!page.value().contains('\t'));
}

#[gpui_kit::test]
fn the_field_has_a_name_and_a_hint(cx: &mut TestAppContext) {
    let page = open(cx);
    let (names, hints) = page.cx.update(|window, _| {
        let elements = window.elements();
        let names: Vec<String> = elements
            .iter()
            .filter_map(|e| e.label().map(str::to_owned))
            .collect();
        let hints: Vec<String> = elements
            .iter()
            .filter_map(|e| e.placeholder().map(str::to_owned))
            .collect();
        (names, hints)
    });
    assert!(
        names.iter().any(|name| name == "Commit message"),
        "{names:?}"
    );
    assert!(
        hints.iter().any(|hint| hint == "Say what changed"),
        "{hints:?}"
    );
}
