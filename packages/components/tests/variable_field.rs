mod common;

use gpui_kit::prelude::*;
use gpui_kit::test::{TestInput, TestQueryExt as _};
use gpui_kit::{
    Bounds, Context, ElementInputHandler, Entity, Subscription, TestAppContext, Window, div, point,
    px,
};
use pirap_components::{KnownNames, VariableEvent, VariableField, VariablePlace, VariableText};
use pirap_domain::VarName;
use pirap_themes::Scheme;

use common::{Page, middle, open};

struct Form {
    url: Entity<VariableText>,
    names: KnownNames,
    heard: Vec<VariableEvent>,
    is_disabled: bool,
    _hears: Subscription,
}

fn name(name: &str) -> VarName {
    VarName::parse(name).expect("the test names are valid")
}

fn known(names: &[&str]) -> KnownNames {
    names.iter().map(|text| name(text)).collect()
}

impl Form {
    fn new(text: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url = cx.new(|cx| VariableText::new(text, window, cx));
        let hears = cx.subscribe(&url, |form, _, event: &VariableEvent, _| {
            form.heard.push(event.clone());
        });
        Self {
            url,
            names: known(&["base_url"]),
            heard: Vec::new(),
            is_disabled: false,
            _hears: hears,
        }
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(400.)).p(px(10.)).child(
            VariableField::new("url", "URL", &self.url)
                .hint("Paste a URL")
                .names(&self.names)
                .disabled(self.is_disabled),
        )
    }
}

fn page<'a>(cx: &'a mut TestAppContext, text: &'static str) -> Page<'a, Form> {
    open(cx, (600., 200.), move |window, cx| {
        Form::new(text, window, cx)
    })
}

impl Page<'_, Form> {
    fn text(&mut self) -> String {
        self.view
            .read_with(self.cx, |form, cx| form.url.read(cx).text(cx).to_string())
    }

    fn heard(&mut self) -> Vec<VariableEvent> {
        self.view
            .update(self.cx, |form, _| std::mem::take(&mut form.heard))
    }

    fn reached(&mut self) -> Vec<Option<String>> {
        let heard = self.heard().into_iter();
        heard
            .filter_map(|event| match event {
                VariableEvent::Reached(place) => Some(place.map(|place| place.name.to_string())),
                _ => None,
            })
            .collect()
    }

    fn focus(&mut self) {
        self.change(|form, window, cx| {
            form.url.update(cx, |url, cx| url.focus(window, cx));
        });
    }

    fn labels(&mut self) -> Vec<String> {
        self.cx.update(|window, _| {
            let elements = window.elements();
            elements
                .iter()
                .filter_map(|element| element.label().map(str::to_owned))
                .collect()
        })
    }
}

fn pointed(events: &[VariableEvent]) -> Vec<Option<VariablePlace>> {
    events
        .iter()
        .filter_map(|event| match event {
            VariableEvent::Pointed(place) => Some(place.clone()),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
fn a_name_is_edited_letter_by_letter_and_undone(cx: &mut TestAppContext) {
    let mut page = page(cx, "{{base_url}}/orders");
    page.focus();
    page.press("cmd-left");
    for _ in 0.."{{base".len() {
        page.press("right");
    }
    page.write("2");
    assert_eq!(page.text(), "{{base2_url}}/orders");
    page.write("3");
    assert_eq!(page.text(), "{{base23_url}}/orders", "the caret stays");
    page.press("cmd-z");
    assert_eq!(page.text(), "{{base_url}}/orders");
    page.press("cmd-shift-z");
    assert_eq!(page.text(), "{{base23_url}}/orders");
    let changes = page.heard();
    let changes = changes
        .iter()
        .filter(|event| **event == VariableEvent::Changed);
    assert_eq!(changes.count(), 4);
}

#[gpui_kit::test]
fn the_mouse_on_a_variable_tells_its_name_and_place(cx: &mut TestAppContext) {
    let mut page = page(cx, "{{base_url}}/{{id}}");
    let field = page.bounds("url");
    let y = middle(field).y;
    page.heard();
    page.point_at(point(field.left() + px(20.), y));
    let heard = pointed(&page.heard());
    let [Some(place)] = heard.as_slice() else {
        panic!("one variable is under the mouse: {heard:?}");
    };
    assert_eq!(place.name, name("base_url"));
    assert_eq!(place.range, 0..12);
    assert!(place.bounds.size.width > px(40.), "{place:?}");
    assert!(place.bounds.contains(&point(field.left() + px(20.), y)));
    page.point_at(point(field.left() + px(24.), y));
    assert_eq!(pointed(&page.heard()), [], "it is told once");
    page.point_at(point(field.right() - px(4.), y));
    assert_eq!(pointed(&page.heard()), [None]);
    page.point_at(point(field.left() + px(20.), y));
    page.heard();
    page.point_at(point(px(590.), px(190.)));
    assert_eq!(pointed(&page.heard()), [None], "the mouse left the field");
}

#[gpui_kit::test]
fn the_arrow_keys_reach_a_variable_and_down_enters_it(cx: &mut TestAppContext) {
    let mut page = page(cx, "a{{id}}bc");
    page.focus();
    page.press("cmd-left");
    page.heard();
    page.press("down");
    let entered = |events: Vec<VariableEvent>| {
        let entered = events.into_iter().filter_map(|event| match event {
            VariableEvent::Entered(place) => Some(place),
            _ => None,
        });
        entered.collect::<Vec<_>>()
    };
    assert_eq!(entered(page.heard()), [], "there is no variable here");
    page.press("cmd-left");
    page.heard();
    page.press("right");
    assert_eq!(page.reached(), [Some("id".to_owned())]);
    page.press("down");
    let places = entered(page.heard());
    let [place] = places.as_slice() else {
        panic!("down enters the variable: {places:?}");
    };
    assert_eq!(place.range, 1..7);
    assert!(!place.bounds.is_empty());
    page.press("cmd-right");
    assert_eq!(page.reached(), [None]);
}

#[gpui_kit::test]
fn a_variable_between_two_others_is_the_one_that_starts_at_the_caret(cx: &mut TestAppContext) {
    let mut page = page(cx, "{{a}}{{b}}");
    page.focus();
    page.press("cmd-left");
    page.heard();
    for _ in 0..5 {
        page.press("right");
    }
    assert_eq!(page.reached().last(), Some(&Some("b".to_owned())));
}

#[gpui_kit::test]
fn a_selection_and_a_lost_focus_leave_the_variable(cx: &mut TestAppContext) {
    let mut page = page(cx, "{{id}}");
    page.focus();
    assert_eq!(page.reached(), [Some("id".to_owned())]);
    page.press("cmd-a");
    assert_eq!(page.reached(), [None]);
    page.press("cmd-right");
    assert_eq!(page.reached(), [Some("id".to_owned())]);
    page.cx.update(|window, cx| window.blur(cx));
    page.settle();
    assert_eq!(page.reached(), [None]);
}

#[gpui_kit::test]
fn a_variable_without_a_value_is_said_in_words(cx: &mut TestAppContext) {
    let mut page = page(cx, "{{base_url}}/{{shop}}/{{shop}}");
    let labels = page.labels();
    assert!(
        labels.iter().any(|label| label == "URL, no value for shop"),
        "{labels:?}"
    );
    page.change(|form, _, cx| {
        form.names = known(&["base_url", "shop"]);
        cx.notify();
    });
    let labels = page.labels();
    assert!(labels.iter().any(|label| label == "URL"), "{labels:?}");
}

#[gpui_kit::test]
fn a_variable_has_its_colours_in_both_themes(cx: &mut TestAppContext) {
    let mut page = page(cx, "{{base_url}}/{{shop}}");
    for scheme in [Scheme::Light, Scheme::Dark] {
        page.wear(scheme);
        let tokens = scheme.tokens();
        let decorations = page.view.read_with(page.cx, |form, cx| {
            let input = form.url.read(cx).input().read(cx);
            let decorations = input.decorations().iter();
            decorations
                .map(|one| (one.range.clone(), one.style.color))
                .collect::<Vec<_>>()
        });
        assert_eq!(
            decorations,
            [
                (0..12, Some(tokens.accent.into())),
                (13..21, Some(tokens.red.into()))
            ]
        );
    }
}

#[gpui_kit::test]
fn thai_is_composed_and_backspace_takes_a_letter_with_its_marks(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    page.focus();
    page.write("{{ที่อยู่}}ซื้อ");
    assert_eq!(page.text(), "{{ที่อยู่}}ซื้อ");
    page.press("backspace");
    assert_eq!(page.text(), "{{ที่อยู่}}ซื้");
    page.press("backspace");
    assert_eq!(page.text(), "{{ที่อยู่}}");
    page.press("cmd-z");
    assert_eq!(page.text(), "{{ที่อยู่}}ซื้อ");
    let input = page
        .view
        .read_with(page.cx, |form, cx| form.url.read(cx).input().clone());
    let handler = || ElementInputHandler::new(Bounds::default(), input.clone());
    page.cx.update(|window, cx| {
        TestInput::new(handler(), window).compose_text(None, "ni", Some(2..2), cx);
    });
    page.settle();
    page.cx
        .update(|window, cx| TestInput::new(handler(), window).commit_text("你", cx));
    page.settle();
    assert_eq!(page.text(), "{{ที่อยู่}}ซื้อ你");
}

#[gpui_kit::test]
fn a_long_text_keeps_the_place_of_a_variable_inside_the_field(cx: &mut TestAppContext) {
    let text =
        "https://a-very-long-host-name.example.test/with/a/long/path/{{order_id_of_the_shop}}";
    let mut page = page(cx, text);
    page.focus();
    page.press("cmd-right");
    let field = page.bounds("url");
    let heard = page.heard();
    let reached = heard.iter().rev().find_map(|event| match event {
        VariableEvent::Reached(Some(place)) => Some(place.bounds),
        _ => None,
    });
    let bounds = reached.expect("the caret is at the end of the variable");
    assert!(bounds.left() >= field.left() && bounds.right() <= field.right());
}

#[gpui_kit::test]
fn enter_and_a_set_text_are_told_apart_from_typing(cx: &mut TestAppContext) {
    let mut page = page(cx, "a");
    page.focus();
    page.heard();
    page.press("enter");
    page.press("cmd-enter");
    let enters: Vec<_> = page
        .heard()
        .into_iter()
        .filter(|event| matches!(event, VariableEvent::EnterPressed { .. }))
        .collect();
    assert_eq!(
        enters,
        [false, true].map(|with_command| VariableEvent::EnterPressed { with_command })
    );
    page.change(|form, window, cx| {
        form.url
            .update(cx, |url, cx| url.set_text("{{b}}", window, cx));
    });
    assert_eq!(page.text(), "{{b}}");
    assert!(!page.heard().contains(&VariableEvent::Changed));
}

#[gpui_kit::test]
fn a_disabled_field_takes_no_text(cx: &mut TestAppContext) {
    let mut page = page(cx, "{{id}}");
    page.change(|form, _, cx| {
        form.is_disabled = true;
        cx.notify();
    });
    page.click("url");
    page.cx.simulate_input("x");
    page.settle();
    assert_eq!(page.text(), "{{id}}");
}

#[gpui_kit::test]
fn an_edit_keeps_the_line_breaks_and_tabs_and_shows_them(cx: &mut TestAppContext) {
    let mut page = page(cx, "one\r\ntwo\t{{base_url}}");
    let shown = |page: &mut Page<'_, Form>| {
        page.view.read_with(page.cx, |form, cx| {
            form.url.read(cx).input().read(cx).value().to_string()
        })
    };
    assert_eq!(shown(&mut page), "one␍␊two␉{{base_url}}");
    page.focus();
    page.press("cmd-right");
    page.write("!");
    assert_eq!(page.text(), "one\r\ntwo\t{{base_url}}!");
    page.press("cmd-a");
    page.press("cmd-c");
    let copied = page.cx.read_from_clipboard().and_then(|clip| clip.text());
    assert_eq!(copied.as_deref(), Some("one\r\ntwo\t{{base_url}}!"));
    page.press("cmd-x");
    assert_eq!(page.text(), "");
    let cut = page.cx.read_from_clipboard().and_then(|clip| clip.text());
    assert_eq!(cut.as_deref(), Some("one\r\ntwo\t{{base_url}}!"));
}

#[gpui_kit::test]
fn the_same_text_with_a_break_keeps_the_caret_and_the_undo(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    let set = |page: &mut Page<'_, Form>| {
        page.change(|form, window, cx| {
            form.url
                .update(cx, |url, cx| url.set_text("a\nbcd", window, cx));
        });
    };
    set(&mut page);
    page.focus();
    page.press("cmd-left");
    page.press("right");
    page.write("x");
    page.press("cmd-z");
    page.write("y");
    let edited = page.text();
    page.change(|form, window, cx| {
        form.url
            .update(cx, |url, cx| url.set_text(edited.clone(), window, cx));
    });
    page.write("z");
    assert_eq!(page.text(), "ayz\nbcd");
    page.press("cmd-z");
    page.press("cmd-z");
    assert_eq!(page.text(), "a\nbcd");
}

#[gpui_kit::test]
fn a_paste_keeps_the_breaks_inside_and_drops_one_line_end(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    page.focus();
    for (pasted, kept) in [
        ("Bearer\tabc\ndef\n", "Bearer\tabc\ndef"),
        ("secret\r\n", "secret"),
        ("two\n\n", "two\n"),
    ] {
        page.press("cmd-a");
        page.cx
            .write_to_clipboard(gpui_kit::ClipboardItem::new_string(pasted.to_owned()));
        page.press("cmd-v");
        assert_eq!(page.text(), kept);
    }
}
