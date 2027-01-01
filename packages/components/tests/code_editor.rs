mod common;

use std::ops::Range;

use gpui_kit::base::actions::Cancel;
use gpui_kit::base::test_support::texts;
use gpui_kit::component::highlighter::SyntaxHighlighter;
use gpui_kit::component::input::{EditorState, Rope};
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Entity, Hsla, Subscription, TestAppContext, Window, div};
use pirap_components::{
    CodeEditor, CodeEvent, CodeLanguage, CodeProblem, CodeText, Field, JsonBreak, KnownNames,
    Suggestion, Suggestions,
};
use pirap_domain::{LanguageCode, VarName};
use pirap_text::Language;
use pirap_themes::tokens;

use common::{Page, open};

struct Form {
    text: Entity<CodeText>,
    after: Entity<gpui_kit::component::input::InputState>,
    names: KnownNames,
    is_read_only: bool,
    heard: Vec<CodeEvent>,
    asked_to_close: usize,
    _hears: Subscription,
}

impl Form {
    fn new(
        language: CodeLanguage,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| CodeText::new(language, text.to_owned(), window, cx));
        let hears = cx.subscribe(&text, |form: &mut Self, _, event, _| {
            form.heard.push(*event)
        });
        let names = [VarName::parse("order_id").expect("a name")];
        Self {
            text,
            after: cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx)),
            names: names.into_iter().collect(),
            is_read_only: false,
            heard: Vec::new(),
            asked_to_close: 0,
            _hears: hears,
        }
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editor = CodeEditor::new("body", "Body", &self.text)
            .names(&self.names)
            .read_only(self.is_read_only);
        div()
            .key_context("Dialog")
            .on_action(cx.listener(|form, _: &Cancel, _, _| form.asked_to_close += 1))
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(editor))
            .child(Field::new("after", "After", &self.after))
    }
}

const BODY: &str = "{\"id\":{{order_id}},\"shop\":\"{{shop}}\"}";

fn page<'a>(cx: &'a mut TestAppContext, language: CodeLanguage, text: &str) -> Page<'a, Form> {
    let text = text.to_owned();
    let mut page = open(cx, (600., 400.), move |window, cx| {
        Form::new(language, &text, window, cx)
    });
    page.code(|text, window, cx| text.focus(window, cx));
    page
}

impl Page<'_, Form> {
    fn code<R>(
        &mut self,
        change: impl FnOnce(&mut CodeText, &mut Window, &mut Context<CodeText>) -> R,
    ) -> R {
        self.change(|form, window, cx| form.text.update(cx, |text, cx| change(text, window, cx)))
    }

    fn text(&mut self) -> String {
        self.code(|text, _, cx| text.text(cx).to_string())
    }

    fn editor<R>(&mut self, read: impl FnOnce(&EditorState) -> R) -> R {
        self.code(|text, _, cx| read(text.editor().read(cx)))
    }

    fn heard(&mut self) -> Vec<CodeEvent> {
        self.view
            .update(self.cx, |form, _| std::mem::take(&mut form.heard))
    }

    fn is_in_the_editor(&mut self) -> bool {
        self.code(|text, window, cx| {
            use gpui_kit::Focusable as _;
            text.focus_handle(cx).is_focused(window)
        })
    }

    fn is_said(&mut self, words: &str) -> bool {
        self.cx.update(|window, _| {
            let elements = window.elements();
            let mut labels = elements.iter().filter_map(|element| element.label());
            labels.any(|label| label.contains(words))
        })
    }

    fn is_said_as_text(&mut self, words: &str) -> bool {
        self.cx.update(|window, _| {
            let shown = texts(window);
            shown.iter().any(|text| text.text() == words)
        })
    }

    fn label(&mut self, id: &'static str) -> String {
        self.cx
            .update(|window, _| window.find(id).label().unwrap_or_default().to_owned())
    }
}

#[gpui_kit::test]
fn variables_are_painted_and_told_apart(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, BODY);
    let painted = |page: &mut Page<'_, Form>| page.code(|text, _, cx| text.variables(cx));
    assert_eq!(painted(&mut page), [6..18, 27..35]);
    assert!(page.is_said("no value for shop"));
    page.press("cmd-down");
    page.write(" {{order_id}}");
    assert_eq!(painted(&mut page), [6..18, 27..35, 38..50]);
}

#[gpui_kit::test]
fn formatting_keeps_the_variables_and_can_be_undone(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, BODY);
    assert_eq!(
        page.code(|text, window, cx| text.format(window, cx)),
        Ok(())
    );
    assert_eq!(
        page.text(),
        "{\n  \"id\": {{order_id}},\n  \"shop\": \"{{shop}}\"\n}"
    );
    assert_eq!(page.heard().last(), Some(&CodeEvent::Changed));
    page.press("cmd-z");
    assert_eq!(page.text(), BODY);
    page.code(|text, window, cx| text.set_text("{\n\"a\": [1}\n}", window, cx));
    let refused = page.code(|text, window, cx| text.format(window, cx));
    assert_eq!(refused, Err(JsonBreak { line: 2 }));
    assert_eq!(
        page.text(),
        "{\n\"a\": [1}\n}",
        "a broken text is left alone"
    );
}

#[gpui_kit::test]
fn a_problem_underlines_its_place_and_its_message_leads_there(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "{\n  \"น้ำ\": oops\n}");
    page.code(|text, _, cx| {
        text.set_problems(
            vec![CodeProblem::at_columns(2, 10..14, "oops is no value")],
            cx,
        );
    });
    let ranges = page.editor(|state| {
        let shown = state.diagnostics().expect("an editor has problems");
        shown
            .iter()
            .map(|one| one.range.clone())
            .collect::<Vec<_>>()
    });
    let text = page.text();
    let underlined: Vec<&str> = ranges.into_iter().map(|range| &text[range]).collect();
    assert_eq!(underlined, ["oops"]);
    assert_eq!(page.label("body-problem"), "Line 2: oops is no value");
    page.click("body-problem");
    assert_eq!(page.code(|text, _, cx| text.caret_line(cx)), 2);
    assert!(page.is_in_the_editor());
    page.write("x");
    assert!(!page.is_shown("body-problem"), "an edit makes it old");

    page.code(|text, _, cx| text.set_problems(vec![CodeProblem::at_line(99, "late")], cx));
    assert!(page.is_shown("body-problem"), "a line past the end is held");
}

#[gpui_kit::test]
fn a_problem_after_an_emoji_underlines_its_own_place(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "\"😀\", oops");
    page.code(|text, _, cx| {
        text.set_problems(vec![CodeProblem::at_columns(1, 6..10, "no value")], cx);
    });
    let ranges: Vec<Range<usize>> = page.editor(|state| {
        let shown = state.diagnostics().expect("an editor has problems");
        shown.iter().map(|one| one.range.clone()).collect()
    });
    let text = page.text();
    let underlined: Vec<&str> = ranges.into_iter().map(|range| &text[range]).collect();
    assert_eq!(underlined, ["oops"]);
}

#[gpui_kit::test]
fn a_marked_line_is_told_and_can_be_jumped_to(cx: &mut TestAppContext) {
    let lines: Vec<String> = (1..=300).map(|line| format!("line({line});")).collect();
    let mut page = page(cx, CodeLanguage::JavaScript, &lines.join("\n"));
    page.code(|text, _, cx| text.mark_line(Some(250), cx));
    assert!(page.editor(|state| state.row_bounds(249).is_none()));
    page.code(|text, window, cx| text.jump_to(250, window, cx));
    page.settle();
    assert!(page.editor(|state| state.row_bounds(249).is_some()));
    assert_eq!(page.code(|text, _, cx| text.caret_line(cx)), 250);
    assert!(page.is_said("line 250 is marked"), "a reader hears it too");
}

#[gpui_kit::test]
fn finding_counts_steps_and_gives_the_focus_back(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Plain, "one two\none\nOne");
    page.press("cmd-f");
    page.write("one");
    let found = |page: &mut Page<'_, Form>| {
        page.cx.update(|window, _| {
            let shown = texts(window);
            let mut texts = shown.iter().map(|text| text.text().to_owned());
            texts.find(|text| text.contains(" of ") || text == "No results")
        })
    };
    assert_eq!(found(&mut page).as_deref(), Some("1 of 3"));
    page.press("enter");
    assert_eq!(found(&mut page).as_deref(), Some("2 of 3"));
    page.press("shift-enter");
    page.press("shift-enter");
    assert_eq!(found(&mut page).as_deref(), Some("3 of 3"));
    page.press("cmd-g");
    assert_eq!(found(&mut page).as_deref(), Some("1 of 3"));
    page.write("zzz");
    assert_eq!(found(&mut page).as_deref(), Some("No results"));
    page.press("escape");
    assert!(!page.is_shown("body-query"));
    assert!(page.is_in_the_editor());
    assert_eq!(page.text(), "one two\none\nOne");
}

#[gpui_kit::test]
fn a_line_with_very_many_results_asks_for_more_letters(cx: &mut TestAppContext) {
    let crowded = "{\"id\":7},".repeat(25_000) + "paid";
    let mut page = page(cx, CodeLanguage::Plain, &crowded);
    let says = |page: &mut Page<'_, Form>, words: &str| {
        page.cx.update(|window, _| {
            let shown = texts(window);
            shown.iter().any(|text| text.text() == words)
        })
    };
    let kept =
        |page: &mut Page<'_, Form>| page.editor(|state| state.search_session().matcher.len());
    page.press("cmd-f");
    page.write("id");
    assert!(says(&mut page, "Too many. Type more."));
    assert_eq!(kept(&mut page), 0);
    page.press("cmd-a");
    page.write("paid");
    assert!(says(&mut page, "1 of 1"));
    page.press("cmd-a");
    page.write("id");
    page.code(|text, window, cx| text.set_text("id id", window, cx));
    page.settle();
    assert!(says(&mut page, "1 of 2"), "a new text is searched again");
    page.code(|text, window, cx| text.set_text(crowded, window, cx));
    page.settle();
    assert!(says(&mut page, "Too many. Type more."));
    assert_eq!(kept(&mut page), 0);
}

#[gpui_kit::test]
fn find_takes_a_selection_of_at_most_200_characters(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Plain, "one two");
    let query =
        |page: &mut Page<'_, Form>| page.editor(|state| state.search_session().query.to_string());
    page.press("cmd-f");
    page.write("two");
    for (length, is_taken) in [(200, true), (201, false)] {
        page.code(|text, window, cx| {
            text.set_text("ก".repeat(length), window, cx);
            text.focus(window, cx);
        });
        page.press("cmd-a");
        page.code(|text, window, cx| {
            text.look_for_text("two", window, cx);
            text.open_find(window, cx);
        });
        let wanted = if is_taken {
            "ก".repeat(length)
        } else {
            "two".to_owned()
        };
        assert_eq!(query(&mut page), wanted, "{length}");
    }
    page.press("escape");
    page.press("cmd-a");
    page.press("cmd-f");
    assert!(
        query(&mut page).chars().count() <= 200,
        "also when it opens"
    );
}

#[gpui_kit::test]
fn find_asked_again_keeps_what_was_typed_and_selects_it(cx: &mut TestAppContext) {
    let crowded = "{\"id\":7},".repeat(25_000) + "paid";
    let mut page = page(cx, CodeLanguage::Plain, &crowded);
    page.press("cmd-f");
    page.write("id");
    assert!(page.is_said_as_text("Too many. Type more."));
    page.press("cmd-f");
    assert!(
        page.is_said_as_text("Too many. Type more."),
        "the words are kept"
    );
    page.write("paid");
    assert!(page.is_said_as_text("1 of 1"), "and they were selected");
}

#[gpui_kit::test]
fn another_language_drops_the_problem_and_the_marked_line(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "oops");
    page.code(|text, _, cx| {
        text.set_problems(vec![CodeProblem::at_line(1, "not JSON")], cx);
        text.mark_line(Some(1), cx);
    });
    page.code(|text, _, cx| text.set_language(CodeLanguage::Plain, cx));
    page.settle();
    assert!(!page.is_shown("body-problem"));
    assert_eq!(page.code(|text, _, _| text.marked_line()), None);
    let underlined = page.editor(|state| {
        let shown = state.diagnostics().expect("an editor has problems");
        shown.iter().count()
    });
    assert_eq!(underlined, 0);
}

#[gpui_kit::test]
fn a_long_line_wraps_only_when_asked(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Plain, &"word ".repeat(200));
    let height = |page: &mut Page<'_, Form>| {
        page.editor(|state| {
            state
                .row_bounds(0)
                .map(|bounds| f32::from(bounds.size.height))
        })
    };
    let wrapped = height(&mut page).expect("a line is drawn");
    page.code(|text, window, cx| text.set_wrapped(false, window, cx));
    page.settle();
    let single = height(&mut page).expect("a line is drawn");
    assert!(wrapped > 3. * single, "{wrapped} and {single}");
    assert!((single - 22.75).abs() < 1., "{single}");
    page.code(|text, window, cx| text.set_wrapped(true, window, cx));
    page.settle();
    assert_eq!(height(&mut page), Some(wrapped));
}

#[gpui_kit::test]
fn a_very_long_text_is_not_wrapped(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Plain, "short");
    let wraps =
        |page: &mut Page<'_, Form>| page.code(|text, _, cx| (text.is_wrapped(), text.can_wrap(cx)));
    assert_eq!(wraps(&mut page), (true, true));
    let long = "a line of an answer\n".repeat(60_000);
    page.code(|text, window, cx| text.set_text(long, window, cx));
    assert_eq!(wraps(&mut page), (false, false));
    page.code(|text, window, cx| text.set_wrapped(true, window, cx));
    assert_eq!(wraps(&mut page), (false, false));
    page.code(|text, window, cx| text.set_text("short", window, cx));
    assert_eq!(wraps(&mut page), (true, true), "the wish is kept");
}

#[gpui_kit::test]
fn a_read_only_text_is_read_but_not_changed(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "[1, 2]");
    page.change(|form, _, cx| {
        form.is_read_only = true;
        cx.notify();
    });
    page.press("cmd-down");
    page.press("backspace");
    page.press("enter");
    page.press("x");
    assert_eq!(page.text(), "[1, 2]");
    page.press("cmd-a");
    page.press("cmd-c");
    let copied = page.cx.read_from_clipboard().and_then(|clip| clip.text());
    assert_eq!(copied.as_deref(), Some("[1, 2]"));
    page.press("tab");
    assert!(!page.is_in_the_editor(), "tab goes on");
    page.press("shift-tab");
    assert!(page.is_in_the_editor());
    page.press("shift-tab");
    assert!(!page.is_in_the_editor(), "and back");
}

#[gpui_kit::test]
fn tab_indents_and_leaves_after_escape(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "1");
    page.press("tab");
    assert_eq!(page.text(), "  1");
    assert!(page.is_in_the_editor());
    page.press("escape");
    page.press("tab");
    assert!(!page.is_in_the_editor());
    assert_eq!(page.text(), "  1");
    page.press("shift-tab");
    assert!(page.is_in_the_editor());
    page.press("tab");
    assert!(page.is_in_the_editor(), "it indents again");
}

#[gpui_kit::test]
fn the_way_out_is_told_once_to_a_screen_reader(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "1");
    let in_each = [
        ("en", "Press Esc, then Tab to leave"),
        ("th", "กด Esc แล้วกด Tab เพื่อออก"),
    ];
    for (language, told) in in_each {
        let code = LanguageCode::parse(language).expect("a language");
        page.cx
            .update(|_, cx| pirap_text::speak(Language::of(&code), cx));
        page.settle();
        let labels: Vec<String> = page.cx.update(|window, _| {
            let elements = window.elements();
            let labels = elements.iter().filter_map(|one| one.label());
            labels.map(str::to_owned).collect()
        });
        let telling = labels.iter().filter(|label| label.contains(told)).count();
        assert_eq!(telling, 1, "{labels:?}");
    }
}

#[gpui_kit::test]
fn any_other_key_after_escape_gives_tab_its_meaning_back(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "1");
    page.press("escape");
    page.press("left");
    page.press("tab");
    assert!(page.is_in_the_editor());
    assert_eq!(page.text(), "  1");
}

#[gpui_kit::test]
fn an_arrow_after_escape_keeps_tab_in_the_text(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "1\n2");
    page.press("escape");
    page.press("down");
    page.press("tab");
    assert!(page.is_in_the_editor());
    assert_eq!(page.text(), "1\n  2");
}

#[gpui_kit::test]
fn escape_that_collapses_cursors_is_not_the_way_out(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Plain, "one\ntwo");
    page.press("cmd-alt-down");
    page.press("escape");
    page.press("tab");
    assert!(
        page.is_in_the_editor(),
        "the first escape only left one cursor"
    );
    page.press("escape");
    page.press("tab");
    assert!(!page.is_in_the_editor());
}

#[gpui_kit::test]
fn the_way_out_does_not_close_a_dialog_around_the_editor(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "1");
    let asked =
        |page: &mut Page<'_, Form>| page.view.read_with(page.cx, |form, _| form.asked_to_close);
    page.press("escape");
    assert_eq!(asked(&mut page), 0);
    page.press("escape");
    assert_eq!(asked(&mut page), 1, "the next one is the dialog's");
}

#[gpui_kit::test]
fn command_and_enter_is_told_and_writes_nothing(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "1");
    page.heard();
    page.press("cmd-enter");
    assert_eq!(page.heard(), [CodeEvent::CommandEnterPressed]);
    page.press("enter");
    assert_eq!(page.heard(), [CodeEvent::Changed]);
    assert_eq!(page.text(), "\n1");
}

#[gpui_kit::test]
fn a_suggestion_from_the_caller_is_put_in(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::JavaScript, "");
    page.code(|text, _, cx| {
        text.suggest(
            |text, caret, _| {
                let start = text[..caret].rfind(' ').map_or(0, |space| space + 1);
                let items = if text[start..caret].starts_with("pm.re") {
                    vec![Suggestion {
                        label: "pm.response.json()".into(),
                        kind: "JSON".into(),
                        about: "The body as JSON".into(),
                        insert: "pm.response.json()".into(),
                    }]
                } else {
                    Vec::new()
                };
                Suggestions {
                    replaces: start..caret,
                    items,
                }
            },
            cx,
        );
    });
    page.write("x = ");
    for letter in ["p", "m", ".", "r", "e"] {
        page.write(letter);
    }
    page.press("enter");
    assert_eq!(page.text(), "x = pm.response.json()");
}

#[gpui_kit::test]
fn every_language_has_colours(cx: &mut TestAppContext) {
    let page = page(cx, CodeLanguage::Plain, "");
    let (violet, green, theme) = page.cx.update(|_, cx| {
        let tokens = tokens(cx);
        let theme = gpui_kit::component::Theme::global(cx)
            .highlight_theme
            .clone();
        (Hsla::from(tokens.violet), Hsla::from(tokens.green), theme)
    });
    let ink = |language: &str, text: &str, word: &str| {
        let rope = Rope::from(text);
        let mut highlighter = SyntaxHighlighter::new(language);
        highlighter.update(None, &rope, None);
        let start = text.find(word).expect("the word is in the text");
        let styles = highlighter.styles(&(start..start + word.len()), theme.as_ref());
        styles.first().and_then(|(_, style)| style.color)
    };
    let near = |found: Option<Hsla>, wanted: Hsla| {
        let found = found.expect("the word has a colour");
        assert!(
            (found.h - wanted.h).abs() < 0.01,
            "{found:?} and {wanted:?}"
        );
    };
    near(ink("json", "{\"key\": \"text\"}", "\"key\""), violet);
    near(ink("json", "{\"key\": \"text\"}", "\"text\""), green);
    near(ink("javascript", "const a = 'b';", "const"), violet);
    near(ink("graphql", "query A { b(c: \"d\") }", "query"), violet);
    near(ink("graphql", "query A { b(c: \"d\") }", "\"d\""), green);
    near(ink("html", "<a b=\"c\"/>", "c"), green);
    near(
        ink("markdown", "```json\n{\"key\": 1}\n```\n", "\"key\""),
        violet,
    );
}

#[test]
fn format_refuses_what_is_not_json_and_leaves_its_strings() {
    for text in [
        "{'a  b': 'x,  y'}",
        "{\"a\":`x  y`}",
        "{\"a\" \"b\" 1}",
        "[1,,2]",
        "[1,]",
        "{\"a\":1,}",
        "{a:1}",
        "{\"a\": hello  world}",
        "{\"a\":1}{\"b\":2}",
        "01",
        "{\"a\":1,\u{a0}\"b\":2}",
        "{ }}",
    ] {
        assert!(pirap_components::formatted_json(text).is_err(), "{text}");
    }
    for text in [
        "-0.5e+3",
        "{\"a\":{{x}}{{y}}, {{more}}}",
        "[1{{zeros}}, {{list}}]",
        "\u{feff}{}",
    ] {
        let formatted = pirap_components::formatted_json(text);
        assert!(formatted.is_ok(), "{text}: {formatted:?}");
    }
}

#[test]
fn a_name_never_crosses_the_end_of_a_string() {
    for (text, wanted) in [
        (
            "{\"open\":\"{{\",\"close\":\"}}\"}",
            "{\n  \"open\": \"{{\",\n  \"close\": \"}}\"\n}",
        ),
        (
            "[\"{{\",{{x}},\"}}\"]",
            "[\n  \"{{\",\n  {{x}},\n  \"}}\"\n]",
        ),
    ] {
        let formatted = pirap_components::formatted_json(text);
        assert_eq!(formatted.as_deref(), Ok(wanted), "{text}");
    }
}

#[test]
fn format_stops_at_a_depth_that_would_grow_the_text_without_end() {
    let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
    assert!(pirap_components::formatted_json(&nested(128)).is_ok());
    for depth in [129, 100_000] {
        let refused = pirap_components::formatted_json(&nested(depth));
        assert_eq!(refused, Err(JsonBreak { line: 1 }), "{depth}");
    }
}

#[test]
fn the_star_that_opens_a_comment_does_not_close_it() {
    let refused = pirap_components::formatted_json("[/*/ 1]");
    assert_eq!(refused, Err(JsonBreak { line: 1 }));
    let formatted = pirap_components::formatted_json("[/*/ hi , x */ 1]");
    assert_eq!(formatted.as_deref(), Ok("[ /*/ hi , x */\n  1\n]"));
}

#[gpui_kit::test]
fn formatting_keeps_the_windows_line_ends(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, "{\r\n\"a\":1\r\n}\r\n");
    let formatted = page.code(|text, window, cx| text.format(window, cx));
    assert_eq!(formatted, Ok(()));
    assert_eq!(page.text(), "{\r\n  \"a\": 1\r\n}\r\n");
}

#[gpui_kit::test]
fn another_language_colours_the_json_around_variables_anew(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Json, BODY);
    let colored = |page: &mut Page<'_, Form>| {
        page.settle();
        page.code(|text, _, cx| text.colored_around_variables(cx).len())
    };
    let as_json = colored(&mut page);
    assert!(as_json > 0);
    page.code(|text, _, cx| text.set_language(CodeLanguage::Plain, cx));
    assert_eq!(colored(&mut page), 0);
    page.code(|text, _, cx| text.set_language(CodeLanguage::Json, cx));
    assert_eq!(colored(&mut page), as_json);
}

#[gpui_kit::test]
fn escape_that_closes_the_suggestions_does_not_let_tab_leave(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::JavaScript, "");
    page.code(|text, _, cx| {
        text.suggest(
            |_, caret, _| Suggestions {
                replaces: 0..caret,
                items: vec![Suggestion {
                    label: "pm.response".into(),
                    kind: "".into(),
                    about: "".into(),
                    insert: "pm.response".into(),
                }],
            },
            cx,
        );
    });
    page.write("p");
    page.press("escape");
    page.press("tab");
    assert!(page.is_in_the_editor());
    assert_eq!(page.text(), "p  ");
    page.press("escape");
    page.press("tab");
    assert!(!page.is_in_the_editor(), "with no list, escape arms it");
}

#[gpui_kit::test]
fn the_limit_of_find_is_checked_after_an_edit(cx: &mut TestAppContext) {
    let mut page = page(cx, CodeLanguage::Plain, "id");
    let found = |page: &mut Page<'_, Form>| {
        page.settle();
        page.editor(|state| state.search_session().matcher.len())
    };
    page.press("cmd-f");
    page.write("id");
    page.code(|text, window, cx| text.focus(window, cx));
    page.press("cmd-a");
    page.cx
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string("id ".repeat(20_010)));
    page.press("cmd-v");
    assert_eq!(found(&mut page), 0);
    assert!(page.is_said_as_text("Too many. Type more."));
    page.press("cmd-a");
    page.write("id id");
    assert_eq!(found(&mut page), 2, "fewer are searched again");
}

type Steps = Vec<(&'static str, std::time::Duration)>;

fn steps_of_showing(cx: &mut TestAppContext, body: String) -> Steps {
    let mut page = page(cx, CodeLanguage::Json, "1");
    page.change(|form, _, cx| {
        form.is_read_only = true;
        cx.notify();
    });
    let mut steps = Steps::new();
    let mut timed = |what: &'static str, step: &mut dyn FnMut()| {
        let started = std::time::Instant::now();
        step();
        steps.push((what, started.elapsed()));
    };
    let body = gpui_kit::SharedString::from(body);
    timed("set_text", &mut || {
        let body = body.clone();
        page.cx.update(|window, cx| {
            page.view.update(cx, |form, cx| {
                form.text
                    .update(cx, |text, cx| text.set_text(body, window, cx))
            })
        });
    });
    timed("first frame", &mut || {
        page.cx.update(|window, cx| window.render_frame(cx));
    });
    page.cx.run_until_parked();
    for _ in 0..3 {
        timed("next frame", &mut || {
            page.cx.update(|window, cx| {
                window.refresh();
                window.render_frame(cx);
            });
        });
    }
    timed("to the end", &mut || {
        page.cx.update(|window, cx| window.press("cmd-down", cx));
    });
    steps
}

#[gpui_kit::test]
#[cfg_attr(debug_assertions, ignore = "measured in a release build")]
fn an_answer_of_ten_megabytes_never_stalls_for_100_milliseconds(cx: &mut TestAppContext) {
    let one = "{\"id\": 12345, \"name\": \"A shop\", \"ok\": true, \"price\": 1.50},";
    for (what, between) in [("many lines", "\n"), ("one line", " ")] {
        let line = format!("{one}{between}");
        let body = format!("[{}]", line.repeat(10 * 1024 * 1024 / line.len()));
        let steps = steps_of_showing(cx, body);
        println!("{what}: {steps:?}");
        for (step, took) in steps {
            assert!(took.as_millis() < 100, "{what}, {step}: {took:?}");
        }
    }
}
