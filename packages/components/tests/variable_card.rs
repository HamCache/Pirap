mod common;

use std::time::Duration;

use gpui_kit::base::test_support::texts;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    Bounds, ClipboardItem, Context, Entity, Focusable as _, Modifiers, MouseButton, Pixels, Point,
    Role, Subscription, TestAppContext, Window, div, point, px,
};
use pirap_components::{
    CardAnswer, CardContent, CardEvent, CardHolder, CardInUse, CardOutcome, CardQuestion, CardSide,
    CardSlot, CardStanding, CardValue, CodeEditor, CodeLanguage, CodeText, CopiedSecret, KeyValue,
    KeyValueColumns, KeyValues, KnownNames, NoCollection, VariableCard, VariableEvent,
    VariableField, VariableText,
};
use pirap_domain::{DocPath, Level, SecretValue, ValueSource, VarName};

use common::{Page, middle, open};

use CardSide::{Collection, Environment};
use CardStanding::{Empty, InUse, Overridden};

const OPENS: Duration = Duration::from_millis(260);
const CLOSES: Duration = Duration::from_millis(210);

fn path(path: &str) -> DocPath {
    path.parse().expect("the paths of the tests are valid")
}

fn holder(document: &str, title: &str) -> CardHolder {
    CardHolder {
        document: path(document),
        title: title.to_owned().into(),
    }
}

fn orders() -> CardHolder {
    holder("collections/orders/collection.yaml", "Orders")
}

fn dev() -> CardHolder {
    holder("environments/dev.yaml", "dev")
}

fn plain(text: &str) -> CardValue {
    CardValue::Plain(text.to_owned().into())
}

const SECRET: CardValue = CardValue::Secret {
    is_on_this_computer: true,
};

fn slot(holder: CardHolder, value: Option<CardValue>, standing: CardStanding) -> CardSlot {
    CardSlot {
        holder,
        value,
        standing,
        is_in_a_draft: false,
        problem: None,
    }
}

fn in_use(value: CardValue, level: Level, source: ValueSource, holder: CardHolder) -> CardInUse {
    CardInUse {
        value,
        level,
        source,
        holder: Some(holder),
    }
}

fn usual() -> CardContent {
    CardContent {
        name: VarName::parse("base_url").expect("a valid name"),
        in_use: Some(in_use(
            plain("http://dev"),
            Level::Environment,
            ValueSource::Document,
            dev(),
        )),
        is_secret_somewhere: false,
        collection: Ok(slot(orders(), Some(plain("http://old")), Overridden)),
        environment: slot(dev(), Some(plain("http://dev")), InUse),
    }
}

fn secret() -> CardContent {
    CardContent {
        in_use: Some(in_use(
            SECRET,
            Level::Environment,
            ValueSource::SecretFile,
            dev(),
        )),
        is_secret_somewhere: true,
        collection: Ok(slot(orders(), None, Empty)),
        environment: slot(dev(), Some(SECRET), InUse),
        ..usual()
    }
}

struct Screen {
    url: Entity<VariableText>,
    body: Entity<CodeText>,
    params: Entity<KeyValues>,
    card: Entity<VariableCard>,
    content: CardContent,
    heard: Vec<CardEvent>,
    top: f32,
    left: f32,
    _hears: Vec<Subscription>,
}

impl Screen {
    fn new(content: CardContent, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let url = cx.new(|cx| VariableText::new("{{base_url}}/{{shop}}/orders", window, cx));
        let text = "{\n  \"url\": {{base_url}}\n}";
        let body = cx.new(|cx| CodeText::new(CodeLanguage::Json, text, window, cx));
        let rows = vec![KeyValue::new("from", "{{base_url}}")];
        let params =
            cx.new(|_| KeyValues::new("params", "Params", KeyValueColumns::KeyAndValue, rows));
        let card = cx.new(VariableCard::new);
        let hears = vec![
            VariableCard::follow(&card, &url, window, cx),
            VariableCard::follow(&card, &body, window, cx),
            VariableCard::follow(&card, &params, window, cx),
            cx.subscribe_in(&card, window, |screen, card, event, window, cx| {
                screen.heard.push(event.clone());
                if let CardEvent::Opened(name) = event {
                    let content = CardContent {
                        name: name.clone(),
                        ..screen.content.clone()
                    };
                    card.update(cx, |card, cx| card.show(content, window, cx));
                }
            }),
        ];
        Self {
            url,
            body,
            params,
            card,
            content,
            heard: Vec::new(),
            top: 20.,
            left: 20.,
            _hears: hears,
        }
    }
}

impl Render for Screen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let names: KnownNames = [self.content.name.clone()].into_iter().collect();
        div()
            .size_full()
            .overflow_hidden()
            .pt(px(self.top))
            .pl(px(self.left))
            .child(
                div()
                    .w(px(420.))
                    .child(VariableField::new("url", "URL", &self.url).names(&names)),
            )
            .child(
                div()
                    .w(px(420.))
                    .h(px(90.))
                    .child(CodeEditor::new("body", "Body", &self.body)),
            )
            .child(div().w(px(420.)).child(self.params.clone()))
            .child(self.card.clone())
    }
}

fn page(cx: &mut TestAppContext, content: CardContent) -> Page<'_, Screen> {
    open(cx, (900., 624.), move |window, cx| {
        Screen::new(content, window, cx)
    })
}

impl Page<'_, Screen> {
    fn wait(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.settle();
    }

    fn variable(&mut self) -> Point<Pixels> {
        let field = self.bounds("url");
        point(field.left() + px(30.), middle(field).y)
    }

    fn away(&mut self) {
        self.point_at(point(px(890.), px(4.)));
    }

    fn hover(&mut self) {
        let variable = self.variable();
        self.point_at(variable);
        self.wait(OPENS);
    }

    fn is_open(&mut self) -> bool {
        self.is_shown("variable-card")
    }

    fn enter(&mut self) {
        self.change(|screen, window, cx| {
            screen.url.update(cx, |url, cx| url.focus(window, cx));
        });
        self.press("cmd-left");
        self.press("alt-enter");
        assert!(self.is_open());
    }

    fn type_over(&mut self, text: &str) {
        self.press("cmd-a");
        self.write(text);
    }

    fn heard(&mut self) -> Vec<CardEvent> {
        self.view
            .update(self.cx, |screen, _| std::mem::take(&mut screen.heard))
    }

    fn asked_to_save(&mut self) -> Vec<(CardSide, String, Option<CardAnswer>)> {
        let heard = self.heard().into_iter();
        heard
            .filter_map(|event| match event {
                CardEvent::SaveAsked {
                    side,
                    value,
                    answer,
                } => Some((side, value.expose().to_owned(), answer)),
                _ => None,
            })
            .collect()
    }

    fn tell(&mut self, outcome: CardOutcome, content: CardContent) {
        self.change(|screen, window, cx| {
            screen
                .card
                .update(cx, |card, cx| card.tell(outcome, content, window, cx));
        });
    }

    fn says(&mut self, words: &str) -> bool {
        self.cx.update(|window, _| {
            let shown = texts(window);
            shown.iter().any(|text| text.text().contains(words))
        })
    }

    fn shows_anywhere(&mut self, words: &str) -> bool {
        let is_said = self.says(words);
        self.cx.update(|window, _| {
            let elements = window.elements();
            let has = |text: Option<&str>| text.is_some_and(|text| text.contains(words));
            is_said || (elements.iter()).any(|one| has(one.label()) || has(one.value()))
        })
    }

    fn text_of(&mut self, id: &'static str) -> Option<String> {
        self.cx
            .update(|window, _| window.find(id).value().map(str::to_owned))
    }

    fn url_is_focused(&mut self) -> bool {
        let url = self.view.read_with(self.cx, |screen, _| screen.url.clone());
        self.cx
            .update(|window, cx| url.focus_handle(cx).is_focused(window))
    }

    fn card_bounds(&mut self) -> Bounds<Pixels> {
        self.bounds("variable-card")
    }
}

#[gpui_kit::test]
fn the_card_opens_when_the_mouse_rests_on_a_variable(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    let variable = page.variable();
    page.point_at(variable);
    page.wait(Duration::from_millis(200));
    assert!(!page.is_open(), "it waits");
    page.wait(Duration::from_millis(60));
    assert!(page.is_open());
    assert!(page.says("Collection Vars") && page.says("Orders") && page.says("Overridden"));
    assert!(page.says("Environment") && page.says("dev") && page.says("In use"));
    assert_eq!(
        page.text_of("variable-card-collection").as_deref(),
        Some("http://old")
    );
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("http://dev")
    );
    page.away();
    page.wait(Duration::from_millis(150));
    assert!(page.is_open(), "there is time to come back");
    page.wait(Duration::from_millis(60));
    assert!(!page.is_open());
    assert_eq!(page.heard().last(), Some(&CardEvent::Closed));
}

#[gpui_kit::test]
fn a_mouse_that_passes_by_or_selects_text_opens_nothing(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    let variable = page.variable();
    page.point_at(variable);
    page.wait(Duration::from_millis(100));
    page.away();
    page.wait(OPENS * 2);
    assert!(!page.is_open());
    page.cx
        .simulate_mouse_down(variable, MouseButton::Left, Modifiers::default());
    let end = variable + point(px(20.), px(0.));
    page.cx
        .simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    page.wait(OPENS * 2);
    assert!(!page.is_open());
}

#[gpui_kit::test]
fn the_card_stays_while_the_mouse_is_on_the_way_and_on_it(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.hover();
    let card = page.card_bounds();
    let variable = page.variable();
    let between = point(variable.x, card.top() - px(3.));
    page.point_at(between);
    page.wait(CLOSES * 4);
    assert!(
        page.is_open(),
        "a slow mouse between the variable and the card"
    );
    page.point_at(middle(card));
    page.wait(CLOSES * 4);
    assert!(page.is_open());
    page.away();
    page.wait(CLOSES);
    assert!(!page.is_open());
}

#[gpui_kit::test]
fn another_variable_takes_the_card_over(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.hover();
    let variable = page.variable();
    page.point_at(variable + point(px(90.), px(0.)));
    page.wait(OPENS);
    assert!(page.is_open());
    assert!(page.cx.update(|window, _| {
        let card = window.find("variable-card");
        card.label().is_some_and(|label| label.contains("shop"))
    }));
}

#[gpui_kit::test]
fn the_keyboard_opens_the_card_from_every_place_and_gets_its_focus_back(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    for place in ["url", "body", "params"] {
        for keys in ["alt-enter", "down"] {
            if keys == "down" && place == "body" {
                continue;
            }
            page.change(|screen, window, cx| match place {
                "url" => screen.url.update(cx, |url, cx| url.focus(window, cx)),
                "body" => screen.body.update(cx, |body, cx| {
                    body.focus(window, cx);
                    body.jump_to(2, window, cx);
                }),
                _ => {}
            });
            if place == "params" {
                page.click("value-0");
            }
            page.press(if place == "body" { "end" } else { "cmd-left" });
            if place == "body" {
                page.press("left");
            }
            let before = page.cx.update(|window, cx| window.focused(cx));
            page.press(keys);
            assert!(page.is_open(), "{place} {keys}");
            page.write("!");
            assert_eq!(
                page.text_of("variable-card-environment").as_deref(),
                Some("http://dev!"),
                "{place}: the value in use has the focus"
            );
            page.press("escape");
            assert!(!page.is_open(), "{place}");
            let after = page.cx.update(|window, cx| window.focused(cx));
            assert_eq!(before, after, "{place} {keys}");
            assert!(page.asked_to_save().is_empty());
        }
    }
}

#[gpui_kit::test]
fn the_mouse_opens_the_card_in_the_code_and_in_a_table(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    let body = page.view.read_with(page.cx, |screen, cx| {
        let editor = screen.body.read(cx).editor().clone();
        editor.read(cx).input_bounds()
    });
    let mut opened = Vec::new();
    for y in 1..9 {
        page.point_at(point(
            body.left() + px(150.),
            body.top() + px(y as f32 * 10.),
        ));
        page.wait(OPENS);
        opened.push(page.is_open());
        page.away();
        page.wait(CLOSES);
        assert!(!page.is_open());
    }
    page.point_at(point(body.left() + px(400.), body.top() + px(35.)));
    page.wait(OPENS);
    assert!(!page.is_open(), "the empty part of its line");
    let lines = opened.iter().filter(|is_open| **is_open).count();
    assert!((1..=3).contains(&lines), "only on its line: {opened:?}");
    let cell = page.bounds("value-0");
    page.point_at(point(cell.left() + px(20.), middle(cell).y));
    page.wait(OPENS);
    assert!(page.is_open());
}

#[gpui_kit::test]
fn the_card_never_covers_its_variable_and_stays_in_the_window(cx: &mut TestAppContext) {
    let mut content = usual();
    content.is_secret_somewhere = true;
    content.in_use = Some(in_use(
        plain("from a folder"),
        Level::Folder { depth: 0 },
        ValueSource::Document,
        holder("collections/orders/refunds/folder.yaml", "Refunds"),
    ));
    content.collection = Ok(slot(orders(), None, Empty));
    let mut page = page(cx, content);
    for top in [0., 150., 290., 330., 450., 590.] {
        for left in [0., 480.] {
            page.change(|screen, _, cx| {
                (screen.top, screen.left) = (top, left);
                cx.notify();
            });
            page.enter();
            page.settle();
            let (card, field) = (page.card_bounds(), page.bounds("url"));
            let window = Bounds::new(Point::default(), gpui_kit::size(px(900.), px(624.)));
            assert!(
                card.left() >= px(8.) && card.right() <= px(892.),
                "{top} {left}"
            );
            assert!(
                card.top() >= px(8.) && card.bottom() <= px(616.),
                "{top}: {card:?}"
            );
            assert!(window.contains(&card.origin));
            let line = Bounds::from_corners(
                point(field.left(), middle(field).y - px(8.)),
                point(field.right(), middle(field).y + px(8.)),
            );
            assert!(!card.intersects(&line), "{top} {left}: {card:?} {field:?}");
            page.press("escape");
        }
    }
}

#[gpui_kit::test]
fn return_saves_only_what_was_typed(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("http://new");
    page.heard();
    page.press("enter");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "http://new".to_owned(), None)]
    );
    assert!(page.says("Saving"));
    page.write("x");
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("http://new"),
        "nothing changes while it is saved"
    );
    let mut saved = usual();
    saved.environment.value = Some(plain("http://new"));
    page.tell(CardOutcome::Saved, saved);
    assert!(page.says("Saved to environment dev"));
    assert!(page.is_shown("variable-card-undo"));
    page.press("enter");
    assert!(!page.is_open(), "there is nothing more to save");
    assert!(page.url_is_focused());
}

#[gpui_kit::test]
fn both_values_are_saved_one_after_the_other_and_undone_backwards(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("two");
    page.press("shift-tab");
    page.press("shift-tab");
    page.type_over("one");
    page.heard();
    page.press("enter");
    assert_eq!(page.asked_to_save(), [(Collection, "one".to_owned(), None)]);
    let mut content = usual();
    content.collection = Ok(slot(orders(), Some(plain("one")), Overridden));
    page.tell(CardOutcome::Saved, content.clone());
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "two".to_owned(), None)]
    );
    content.environment.value = Some(plain("two"));
    page.tell(CardOutcome::Saved, content);
    assert!(page.says("Saved to both"));
    page.click("variable-card-undo");
    assert_eq!(
        page.heard(),
        [CardEvent::UndoAsked(vec![Environment, Collection])]
    );
    page.tell(CardOutcome::Undone, usual());
    assert!(page.says("Undone"));
    assert_eq!(
        page.text_of("variable-card-collection").as_deref(),
        Some("http://old")
    );
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("http://dev")
    );
}

#[gpui_kit::test]
fn typed_text_stays_when_the_mouse_leaves_and_a_click_outside_saves_it(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.hover();
    page.click("variable-card-environment");
    page.type_over("http://typed");
    page.away();
    page.wait(CLOSES * 20);
    assert!(page.is_open());
    page.change(|screen, window, cx| {
        screen.url.update(cx, |url, cx| url.focus(window, cx));
    });
    let card = page.card_bounds();
    page.point_at(middle(card));
    page.away();
    page.wait(CLOSES * 20);
    assert!(page.is_open(), "also when the focus is somewhere else");
    let variable = page.variable();
    page.point_at(variable + point(px(90.), px(0.)));
    page.wait(OPENS * 4);
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("http://typed"),
        "another variable does not take it over"
    );
    page.heard();
    page.cx
        .simulate_click(point(px(890.), px(610.)), Modifiers::default());
    page.settle();
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "http://typed".to_owned(), None)]
    );
    let mut saved = usual();
    saved.environment.value = Some(plain("http://typed"));
    page.tell(CardOutcome::Saved, saved);
    page.away();
    page.wait(Duration::from_secs(3));
    assert!(page.is_shown("variable-card-undo"), "there is time to undo");
    page.wait(Duration::from_secs(4));
    assert!(!page.is_open());
}

#[gpui_kit::test]
fn a_click_outside_closes_a_card_with_nothing_typed(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.cx
        .simulate_click(point(px(890.), px(610.)), Modifiers::default());
    page.settle();
    assert!(!page.is_open());
    assert!(page.url_is_focused());
    assert!(page.asked_to_save().is_empty());
}

#[gpui_kit::test]
fn escape_and_typing_in_the_field_close_a_card_of_the_mouse(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.change(|screen, window, cx| {
        screen.url.update(cx, |url, cx| url.focus(window, cx));
    });
    page.hover();
    assert!(page.is_open());
    assert!(page.url_is_focused(), "the mouse takes no focus");
    page.press("escape");
    assert!(!page.is_open());
    page.away();
    page.hover();
    assert!(page.is_open());
    page.press("cmd-right");
    page.write("x");
    assert!(!page.is_open());
}

#[gpui_kit::test]
fn escape_and_cancel_throw_away_what_was_typed(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    for way in ["escape", "cancel"] {
        page.enter();
        page.type_over("http://typed");
        page.heard();
        if way == "cancel" {
            page.click("variable-card-cancel");
        } else {
            page.press("escape");
        }
        assert_eq!(page.heard(), [CardEvent::Closed], "{way}");
        assert!(page.url_is_focused());
        page.enter();
        assert_eq!(
            page.text_of("variable-card-environment").as_deref(),
            Some("http://dev")
        );
        page.press("escape");
    }
}

#[gpui_kit::test]
fn a_value_that_looks_like_a_secret_is_asked_about(cx: &mut TestAppContext) {
    for (press_first, button, wanted) in [
        (false, "variable-card-secret", CardAnswer::KeepSecret),
        (false, "variable-card-as-is", CardAnswer::SaveAsItIs),
        (true, "variable-card-as-is", CardAnswer::NotASecret),
    ] {
        let mut page = page(cx, usual());
        page.enter();
        page.type_over("made-up-token");
        page.press("enter");
        page.heard();
        let question = CardQuestion::LooksSecret { copy_of: None };
        page.tell(CardOutcome::NeedsAnswer(question), usual());
        assert!(page.says("dev.yaml, which git keeps"));
        assert!(page.asked_to_save().is_empty());
        if press_first {
            page.click("variable-card-not-secret");
        }
        page.click(button);
        assert_eq!(
            page.asked_to_save(),
            [(Environment, "made-up-token".to_owned(), Some(wanted))]
        );
    }
}

#[gpui_kit::test]
fn a_question_is_cancelled_without_losing_the_text(cx: &mut TestAppContext) {
    let mut content = usual();
    content.is_secret_somewhere = true;
    let mut page = page(cx, content.clone());
    page.enter();
    page.type_over("4821");
    page.press("enter");
    let question = CardQuestion::SecretElsewhere {
        title: "staging".into(),
    };
    page.tell(CardOutcome::NeedsAnswer(question), content.clone());
    assert!(page.says("base_url is a secret in staging but a plain value in dev"));
    assert!(!page.is_shown("variable-card-not-secret"));
    page.away();
    page.wait(CLOSES * 30);
    page.cx
        .simulate_click(point(px(890.), px(610.)), Modifiers::default());
    page.settle();
    assert!(
        page.is_shown("variable-card-alarm"),
        "it waits for an answer"
    );
    page.click("variable-card-cancel");
    assert!(!page.is_shown("variable-card-alarm"));
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("4821")
    );
    page.heard();
    page.press("enter");
    let copy = CardQuestion::LooksSecret {
        copy_of: Some(CopiedSecret {
            variable: VarName::parse("api_token").expect("a valid name"),
            title: "staging".into(),
        }),
    };
    page.tell(CardOutcome::NeedsAnswer(copy), content);
    assert!(page.says("a copy of the secret api_token in staging"));
    page.press("escape");
    assert!(page.is_open(), "Escape takes back the question first");
}

#[gpui_kit::test]
fn a_failed_save_says_why_and_keeps_the_text(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("http://typed");
    page.press("enter");
    page.tell(
        CardOutcome::Failed("dev.yaml is read-only.".into()),
        usual(),
    );
    assert!(page.says("Could not save. dev.yaml is read-only. Your text is still here"));
    page.away();
    page.wait(CLOSES * 60);
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("http://typed")
    );
    page.heard();
    page.click("variable-card-save");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "http://typed".to_owned(), None)]
    );
}

#[gpui_kit::test]
fn a_change_from_elsewhere_keeps_the_text_and_shows_the_new_value(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("mine");
    let mut content = usual();
    content.environment.value = Some(plain("theirs"));
    let changed = content.clone();
    page.change(|screen, window, cx| {
        screen
            .card
            .update(cx, |card, cx| card.show(changed, window, cx));
    });
    assert!(page.says("dev.yaml changed elsewhere. The file now has theirs"));
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("mine")
    );
    page.press("enter");
    page.tell(CardOutcome::ChangedElsewhere, content.clone());
    assert!(page.says("dev.yaml changed elsewhere"));
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("mine")
    );
    content.collection = Ok(slot(orders(), Some(plain("fresh")), Overridden));
    page.change(|screen, window, cx| {
        screen
            .card
            .update(cx, |card, cx| card.show(content, window, cx));
    });
    assert_eq!(
        page.text_of("variable-card-collection").as_deref(),
        Some("fresh"),
        "a value nobody typed over follows the file"
    );
}

#[gpui_kit::test]
fn a_secret_is_dots_until_the_eye_asks_for_it(cx: &mut TestAppContext) {
    let mut page = page(cx, secret());
    page.enter();
    assert!(page.says("Secret"));
    assert!(page.says("stored in *.secret"));
    page.heard();
    page.click(("variable-card-copy", 1usize));
    assert_eq!(page.heard(), [CardEvent::CopyAsked(Environment)]);
    page.tell(CardOutcome::Copied, secret());
    assert!(page.says("Copied"));
    page.click(("variable-card-eye", 1usize));
    assert_eq!(page.heard(), [CardEvent::RevealAsked(Environment)]);
    let value = SecretValue::new("made-up-secret");
    page.change(|screen, window, cx| {
        let card = screen.card.clone();
        card.update(cx, |card, cx| card.reveal(Environment, &value, window, cx));
    });
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("made-up-secret")
    );
    page.press("enter");
    page.enter();
    assert!(!page.shows_anywhere("made-up-secret"));
}

#[gpui_kit::test]
fn a_typed_secret_is_hidden_and_gone_after_it_is_saved(cx: &mut TestAppContext) {
    let mut page = page(cx, secret());
    page.enter();
    page.press("shift-tab");
    page.write("made-up-secret");
    assert!(!page.shows_anywhere("made-up-secret"));
    page.click(("variable-card-eye", 0usize));
    assert_eq!(
        page.text_of("variable-card-collection").as_deref(),
        Some("made-up-secret")
    );
    page.click(("variable-card-eye", 0usize));
    assert!(!page.shows_anywhere("made-up-secret"));
    page.click("variable-card-save");
    let asked = page.heard();
    assert!(!format!("{asked:?}").contains("made-up"), "{asked:?}");
    let mut saved = secret();
    saved.collection = Ok(slot(orders(), Some(SECRET), Overridden));
    page.tell(CardOutcome::Saved, saved);
    assert!(page.says("Saved to Vars of Orders"));
    assert!(!page.shows_anywhere("made-up-secret"));
    assert!(page.is_shown(("variable-card-copy", 0usize)));
}

#[gpui_kit::test]
fn a_plain_value_that_became_a_secret_is_hidden_at_once(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("made-up-token");
    page.press("enter");
    let question = CardQuestion::LooksSecret { copy_of: None };
    page.tell(CardOutcome::NeedsAnswer(question), usual());
    page.click("variable-card-secret");
    let mut saved = usual();
    saved.environment.value = Some(SECRET);
    page.tell(CardOutcome::Saved, saved);
    assert!(!page.shows_anywhere("made-up-token"));
    page.write("x");
    assert!(
        page.is_shown("variable-card-save"),
        "the focus is still there"
    );
}

#[gpui_kit::test]
fn an_empty_place_hides_what_is_typed_once_the_variable_is_a_secret(cx: &mut TestAppContext) {
    let mut content = usual();
    content.collection = Ok(slot(orders(), None, Empty));
    let mut page = page(cx, content.clone());
    page.enter();
    content.is_secret_somewhere = true;
    page.change(|screen, window, cx| {
        let card = screen.card.clone();
        card.update(cx, |card, cx| card.show(content, window, cx));
    });
    page.press("shift-tab");
    page.write("made-up-secret");
    assert!(!page.shows_anywhere("made-up-secret"));
    assert!(page.is_shown(("variable-card-eye", 0usize)));
}

#[gpui_kit::test]
fn a_secret_that_is_not_here_says_so(cx: &mut TestAppContext) {
    let mut content = secret();
    content.environment.value = Some(CardValue::Secret {
        is_on_this_computer: false,
    });
    let mut page = page(cx, content);
    page.enter();
    assert!(!page.is_shown(("variable-card-eye", 1usize)));
    assert!(!page.is_shown(("variable-card-copy", 1usize)));
}

#[gpui_kit::test]
fn a_value_of_a_script_is_shown_above_and_can_be_cleared(cx: &mut TestAppContext) {
    let mut content = usual();
    content.in_use = Some(in_use(
        plain("1042"),
        Level::Environment,
        ValueSource::LocalFile,
        dev(),
    ));
    content.environment.standing = Overridden;
    let mut page = page(cx, content);
    page.enter();
    assert!(page.says("The value in use is 1042"));
    assert!(page.says("A script set it on this Mac"));
    page.heard();
    page.click("variable-card-elsewhere");
    assert_eq!(page.heard(), [CardEvent::ClearAsked]);
}

#[gpui_kit::test]
fn a_value_from_a_folder_names_it_and_opens_its_page(cx: &mut TestAppContext) {
    let folder = "collections/orders/refunds/folder.yaml";
    let mut content = usual();
    content.in_use = Some(in_use(
        plain("customer-request"),
        Level::Folder { depth: 0 },
        ValueSource::Document,
        holder(folder, "Refunds"),
    ));
    let mut page = page(cx, content);
    page.enter();
    assert!(page.says("The value in use is customer-request"));
    assert!(page.says("From the Vars of the folder Refunds"));
    page.heard();
    page.click("variable-card-elsewhere");
    assert_eq!(page.heard(), [CardEvent::OpenAsked(path(folder))]);
}

#[gpui_kit::test]
fn a_draft_of_a_collection_opens_its_page(cx: &mut TestAppContext) {
    let mut content = usual();
    if let Ok(collection) = &mut content.collection {
        collection.is_in_a_draft = true;
    }
    let collection = content.collection.as_ref().expect("it has a Collection");
    let collection = collection.holder.document.clone();
    let mut page = page(cx, content);
    page.enter();
    assert!(page.says("Orders has a draft that changes this variable"));
    page.heard();
    page.click("variable-card-draft-above");
    assert_eq!(page.heard(), [CardEvent::OpenAsked(collection)]);
}

#[gpui_kit::test]
fn a_value_in_a_draft_is_shown_and_not_edited_here(cx: &mut TestAppContext) {
    let mut content = usual();
    content.environment.is_in_a_draft = true;
    let mut page = page(cx, content.clone());
    page.enter();
    assert!(page.says("dev has a draft that changes this variable"));
    page.click("variable-card-environment");
    page.write("x");
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("http://dev")
    );
    page.heard();
    page.click("variable-card-draft-below");
    assert_eq!(
        page.heard(),
        [CardEvent::OpenAsked(path("environments/dev.yaml"))]
    );
    page.press("escape");
    page.change(|screen, _, _| screen.content = usual());
    page.enter();
    page.type_over("typed");
    page.press("enter");
    page.tell(CardOutcome::IsInADraft, content);
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("typed"),
        "a draft that came meanwhile does not take the text"
    );
    page.write("!");
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("typed!")
    );
}

#[gpui_kit::test]
fn a_place_without_a_collection_has_one_field_and_says_why(cx: &mut TestAppContext) {
    let mut content = usual();
    content.collection = Err(NoCollection::HeaderSet);
    let mut page = page(cx, content);
    page.enter();
    assert!(!page.is_shown("variable-card-collection"));
    assert!(page.says("A header set belongs to no Collection"));
}

#[gpui_kit::test]
fn without_an_environment_the_second_field_is_global(cx: &mut TestAppContext) {
    let mut content = usual();
    content.in_use = None;
    content.collection = Ok(slot(orders(), None, Empty));
    content.environment = slot(holder("globals.yaml", "Global"), None, Empty);
    let mut page = page(cx, content);
    page.enter();
    assert!(page.says("because no environment is selected"));
    assert!(page.says("No value"));
    page.write("new");
    page.press("enter");
    assert_eq!(page.asked_to_save(), [(Collection, "new".to_owned(), None)]);
}

#[gpui_kit::test]
fn tab_stays_in_the_card_and_every_control_has_a_name(cx: &mut TestAppContext) {
    let mut page = page(cx, secret());
    page.enter();
    page.write("typed");
    for _ in 0..12 {
        page.press("tab");
        let focused = page.cx.update(|window, _| {
            let elements = window.elements();
            let mut focused = elements
                .into_iter()
                .filter(|one| one.focused() == Some(true));
            focused.next_back().map(|one| {
                let name = one.label().unwrap_or_default().to_owned();
                (name, one.role(), one.bounds())
            })
        });
        let (name, role, bounds) = focused.expect("something has the focus");
        assert!(!name.is_empty());
        assert!(
            role.is_some_and(|role| role != Role::GenericContainer),
            "{name}"
        );
        let card = page.card_bounds();
        assert!(card.contains(&middle(bounds)), "{name} is in the card");
    }
}

#[gpui_kit::test]
fn thai_and_lines_come_back_as_they_were(cx: &mut TestAppContext) {
    let mut content = usual();
    content.environment.value = Some(plain("one\n\ttwo\r\nthree"));
    let mut page = page(cx, content);
    page.enter();
    assert!(!page.is_shown("variable-card-save"), "nothing was typed");
    page.press("cmd-down");
    page.write("ที่อยู่");
    page.press("enter");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "one\n\ttwo\r\nthreeที่อยู่".to_owned(), None)]
    );
}

#[gpui_kit::test]
fn pasted_lines_are_kept(cx: &mut TestAppContext) {
    let mut page = page(cx, secret());
    page.enter();
    page.cx
        .write_to_clipboard(ClipboardItem::new_string("made\nup\nlines".to_owned()));
    page.press("cmd-v");
    page.press("enter");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "made\nup\nlines".to_owned(), None)]
    );
}

#[gpui_kit::test]
fn a_reader_hears_how_to_open_the_card(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.change(|screen, window, cx| {
        screen.url.update(cx, |url, cx| url.focus(window, cx));
    });
    page.press("cmd-left");
    let hint = page
        .cx
        .update(|window, _| window.find("variable-card-hint").value().map(str::to_owned));
    assert_eq!(
        hint.as_deref(),
        Some("base_url. Press Option and Return to edit its value.")
    );
}

fn prod() -> CardContent {
    let mut content = usual();
    let holder = holder("environments/prod.yaml", "prod");
    content.environment = slot(holder, Some(plain("http://prod")), InUse);
    content
}

impl Page<'_, Screen> {
    fn show(&mut self, content: CardContent) {
        self.change(|screen, window, cx| {
            let card = screen.card.clone();
            card.update(cx, |card, cx| card.show(content, window, cx));
        });
    }

    fn click_outside(&mut self) {
        self.cx
            .simulate_click(point(px(890.), px(610.)), Modifiers::default());
        self.settle();
    }

    fn paste(&mut self, text: &str) {
        self.cx
            .write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.press("cmd-v");
    }
}

#[gpui_kit::test]
fn a_pasted_line_end_is_not_part_of_the_value(cx: &mut TestAppContext) {
    for end in ["\n", "\r\n", "\r"] {
        let mut page = page(cx, usual());
        page.enter();
        page.press("cmd-a");
        page.paste(&format!("token{end}"));
        page.heard();
        page.press("enter");
        assert_eq!(
            page.asked_to_save(),
            [(Environment, "token".to_owned(), None)],
            "{end:?}"
        );
    }
}

#[gpui_kit::test]
fn pasted_lines_of_a_secret_stay_hidden_until_the_eye_asks(cx: &mut TestAppContext) {
    let mut page = page(cx, secret());
    page.enter();
    page.paste("alpha-line\nbeta-line");
    assert!(!page.shows_anywhere("alpha-line"));
    page.click(("variable-card-eye", 1usize));
    assert!(page.shows_anywhere("alpha-line"));
    page.click(("variable-card-eye", 1usize));
    assert!(!page.shows_anywhere("alpha-line"));
    page.click("variable-card-save");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "alpha-line\nbeta-line".to_owned(), None)]
    );
}

#[gpui_kit::test]
fn a_click_outside_does_not_write_over_a_change_from_elsewhere(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("mine");
    let mut content = usual();
    content.environment.value = Some(plain("theirs"));
    page.show(content.clone());
    page.write("!");
    page.heard();
    page.click_outside();
    assert!(page.asked_to_save().is_empty());
    assert!(page.says("dev.yaml changed elsewhere"));
    page.click("variable-card-save");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "mine!".to_owned(), None)]
    );
    page.tell(CardOutcome::ChangedElsewhere, content);
    page.write("?");
    page.click_outside();
    assert!(page.asked_to_save().is_empty());
    assert!(page.is_open());
}

#[gpui_kit::test]
fn a_value_typed_for_one_environment_is_not_offered_to_another(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("http://typed");
    page.show(prod());
    page.heard();
    assert!(page.says("typed for environment dev"));
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("http://typed")
    );
    page.press("enter");
    page.click("variable-card-save");
    page.click_outside();
    assert!(page.asked_to_save().is_empty());
    assert!(page.is_open());
    page.show(usual());
    assert!(!page.says("typed for environment dev"));
    page.click("variable-card-save");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "http://typed".to_owned(), None)]
    );
}

#[gpui_kit::test]
fn the_other_value_is_saved_while_one_waits_for_its_environment(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("two");
    page.press("shift-tab");
    page.press("shift-tab");
    page.type_over("one");
    page.show(prod());
    page.heard();
    page.click("variable-card-save");
    assert_eq!(page.asked_to_save(), [(Collection, "one".to_owned(), None)]);
    let mut saved = prod();
    saved.collection = Ok(slot(orders(), Some(plain("one")), Overridden));
    page.tell(CardOutcome::Saved, saved);
    assert!(page.asked_to_save().is_empty());
    assert_eq!(
        page.text_of("variable-card-environment").as_deref(),
        Some("two")
    );
}

#[gpui_kit::test]
fn a_question_about_one_environment_is_dropped_after_a_switch(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("made-up-token");
    page.press("enter");
    let question = CardQuestion::LooksSecret { copy_of: None };
    page.tell(CardOutcome::NeedsAnswer(question), usual());
    page.heard();
    page.show(prod());
    assert!(!page.is_shown("variable-card-as-is"));
    assert!(page.asked_to_save().is_empty());
}

#[gpui_kit::test]
fn a_failed_undo_names_the_file_that_was_not_undone(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.press("shift-tab");
    page.press("shift-tab");
    page.type_over("one");
    page.press("enter");
    let mut saved = usual();
    saved.collection = Ok(slot(orders(), Some(plain("one")), Overridden));
    page.tell(CardOutcome::Saved, saved.clone());
    page.click("variable-card-undo");
    page.tell(CardOutcome::CouldNotUndo(Collection), saved);
    assert!(page.says("because collection.yaml changed elsewhere"));
}

#[gpui_kit::test]
fn a_hint_stays_when_another_text_has_nothing_to_say(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.change(|screen, window, cx| {
        screen.url.update(cx, |url, cx| url.focus(window, cx));
    });
    page.press("cmd-left");
    page.change(|screen, _, cx| {
        screen
            .body
            .update(cx, |_, cx| cx.emit(VariableEvent::Reached(None)));
    });
    assert_eq!(
        page.text_of("variable-card-hint").as_deref(),
        Some("base_url. Press Option and Return to edit its value.")
    );
}

#[gpui_kit::test]
fn escape_outside_the_card_drops_what_was_typed_for_another_environment(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("http://typed");
    page.show(prod());
    page.change(|screen, window, cx| {
        screen.url.update(cx, |url, cx| url.focus(window, cx));
    });
    assert!(page.says("press Escape"));
    page.heard();

    page.press("escape");

    assert!(!page.is_open());
    assert_eq!(page.heard(), [CardEvent::Closed]);
    assert!(page.url_is_focused());
}

fn theirs(side: CardSide, content: &mut CardContent) {
    match side {
        Collection => content.collection = Ok(slot(orders(), Some(plain("theirs")), Overridden)),
        Environment => content.environment.value = Some(plain("theirs")),
    }
}

impl Page<'_, Screen> {
    fn type_in_both(&mut self, collection: &str, environment: &str) {
        self.enter();
        self.type_over(environment);
        self.click("variable-card-collection");
        self.type_over(collection);
        self.heard();
    }
}

#[gpui_kit::test]
fn a_question_is_dropped_when_the_file_changes_under_it(cx: &mut TestAppContext) {
    for comes_with_the_question in [false, true] {
        let mut page = page(cx, usual());
        page.enter();
        page.type_over("made-up-token");
        page.press("enter");
        page.heard();
        let mut changed = usual();
        theirs(Environment, &mut changed);
        let question = CardOutcome::NeedsAnswer(CardQuestion::LooksSecret { copy_of: None });
        if comes_with_the_question {
            page.tell(question, changed);
        } else {
            page.tell(question, usual());
            page.show(changed);
        }
        assert!(!page.is_shown("variable-card-as-is"));
        assert!(page.says("dev.yaml changed elsewhere. The file now has theirs"));
        page.click_outside();
        assert!(page.asked_to_save().is_empty());
        page.click("variable-card-save");
        assert_eq!(
            page.asked_to_save(),
            [(Environment, "made-up-token".to_owned(), None)]
        );
    }
}

#[gpui_kit::test]
fn the_second_value_is_not_saved_over_a_change_during_the_first(cx: &mut TestAppContext) {
    for comes_with_the_answer in [false, true] {
        let mut page = page(cx, usual());
        page.type_in_both("one", "two");
        page.press("enter");
        assert_eq!(page.asked_to_save(), [(Collection, "one".to_owned(), None)]);
        let mut changed = usual();
        theirs(Environment, &mut changed);
        if !comes_with_the_answer {
            page.show(changed.clone());
        }
        changed.collection = Ok(slot(orders(), Some(plain("one")), Overridden));
        page.tell(CardOutcome::Saved, changed);
        assert!(page.asked_to_save().is_empty());
        assert!(page.says("dev.yaml changed elsewhere. The file now has theirs"));
        page.click_outside();
        assert!(page.asked_to_save().is_empty());
        page.click("variable-card-save");
        assert_eq!(
            page.asked_to_save(),
            [(Environment, "two".to_owned(), None)]
        );
    }
}

#[gpui_kit::test]
fn every_value_that_changed_elsewhere_is_named(cx: &mut TestAppContext) {
    for at_once in [true, false] {
        let mut page = page(cx, usual());
        page.type_in_both("one", "two");
        let mut changed = usual();
        theirs(Collection, &mut changed);
        if !at_once {
            page.show(changed.clone());
        }
        theirs(Environment, &mut changed);
        page.show(changed);
        assert!(page.says("collection.yaml changed elsewhere"));
        assert!(page.says("dev.yaml changed elsewhere"));
        page.click_outside();
        assert!(page.asked_to_save().is_empty());
        page.click("variable-card-save");
        assert_eq!(page.asked_to_save(), [(Collection, "one".to_owned(), None)]);
    }
}

#[gpui_kit::test]
fn a_change_behind_a_failed_save_is_told_before_the_next_save(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.type_in_both("one", "two");
    page.press("enter");
    page.heard();
    let mut changed = usual();
    theirs(Environment, &mut changed);
    page.tell(CardOutcome::Failed("the disk is full".into()), changed);
    assert!(page.says("the disk is full"));
    page.click_outside();
    assert!(page.asked_to_save().is_empty());
    assert!(page.says("dev.yaml changed elsewhere"));
    page.click("variable-card-save");
    assert_eq!(page.asked_to_save(), [(Collection, "one".to_owned(), None)]);
}

#[gpui_kit::test]
fn pasted_lines_are_taken_back_with_undo(cx: &mut TestAppContext) {
    let mut page = page(cx, usual());
    page.enter();
    page.type_over("http://new");
    page.paste("/a\n/b");
    page.press("cmd-z");
    page.press("enter");
    assert_eq!(
        page.asked_to_save(),
        [(Environment, "http://new".to_owned(), None)]
    );
}

#[gpui_kit::test]
fn a_secret_that_comes_after_a_click_outside_stays_hidden(cx: &mut TestAppContext) {
    let mut content = secret();
    content.collection = Ok(slot(orders(), Some(plain("http://old")), Overridden));
    let mut page = page(cx, content);
    page.enter();
    page.click("variable-card-collection");
    page.type_over("one");
    page.click(("variable-card-eye", 1usize));
    page.click_outside();
    assert!(page.is_open(), "it waits for the answer of the save");
    let value = SecretValue::new("made-up-secret");
    page.change(|screen, window, cx| {
        let card = screen.card.clone();
        card.update(cx, |card, cx| card.reveal(Environment, &value, window, cx));
    });
    assert!(!page.shows_anywhere("made-up-secret"));
}
