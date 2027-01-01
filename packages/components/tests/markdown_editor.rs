mod common;

use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::test_support::texts;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    App, Context, Entity, Focusable as _, KeyBinding, SharedString, Subscription, TestAppContext,
    Window, actions, div, px,
};
use pirap_components::{
    MarkdownEditor, MarkdownEvent, MarkdownPanes, MarkdownStatus, MarkdownTool,
};
use pirap_domain::LanguageCode;
use pirap_text::{Language, speak};

use common::{Page, open};

actions!(markdown_editor_test, [OfTheApp]);

const SWITCH: [MarkdownPanes; 3] = [
    MarkdownPanes::Write,
    MarkdownPanes::SideBySide,
    MarkdownPanes::Result,
];

struct Screen {
    editor: Entity<MarkdownEditor>,
    size: (f32, f32),
    heard: Vec<MarkdownEvent>,
    of_the_app: usize,
    _hears: Subscription,
}

impl Render for Screen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = self.size;
        div()
            .size_full()
            .on_action(cx.listener(|screen, _: &OfTheApp, _, _| screen.of_the_app += 1))
            .child(div().w(px(width)).h(px(height)).child(self.editor.clone()))
    }
}

fn page(cx: &mut TestAppContext, text: impl Into<SharedString>) -> Page<'_, Screen> {
    let text = text.into();
    open(cx, (900., 624.), move |window, cx| {
        let editor = cx.new(|cx| MarkdownEditor::new("docs", "Docs", text, window, cx));
        let hears = cx.subscribe(&editor, |screen: &mut Screen, _, event, _| {
            screen.heard.push(event.clone());
        });
        Screen {
            editor,
            size: (900., 624.),
            heard: Vec::new(),
            of_the_app: 0,
            _hears: hears,
        }
    })
}

impl Page<'_, Screen> {
    fn editor<R>(
        &mut self,
        change: impl FnOnce(&mut MarkdownEditor, &mut Window, &mut Context<MarkdownEditor>) -> R,
    ) -> R {
        self.change(|screen, window, cx| {
            let editor = screen.editor.clone();
            editor.update(cx, |editor, cx| change(editor, window, cx))
        })
    }

    fn read<R>(&mut self, read: impl FnOnce(&MarkdownEditor, &App) -> R) -> R {
        let editor = self
            .view
            .read_with(self.cx, |screen, _| screen.editor.clone());
        self.cx.update(|_, cx| read(editor.read(cx), cx))
    }

    fn text(&mut self) -> String {
        self.read(|editor, cx| editor.text(cx).to_string())
    }

    fn selected(&mut self) -> Range<usize> {
        self.read(|editor, cx| {
            let code = editor.code().read(cx);
            code.editor().read(cx).selected_range()
        })
    }

    fn start(&mut self, text: &'static str, selected: Range<usize>) {
        self.editor(|editor, window, cx| {
            editor.set_text(text, window, cx);
            editor.focus(window, cx);
            let state = editor.code().read(cx).editor().clone();
            state.update(cx, |state, cx| state.set_selected_range(selected, cx));
        });
    }

    fn size(&mut self, width: f32, height: f32) {
        self.change(|screen, _, cx| {
            screen.size = (width, height);
            cx.notify();
        });
    }

    fn show(&mut self, panes: MarkdownPanes) {
        self.editor(|editor, _, cx| editor.set_panes(panes, cx));
    }

    fn click_tool(&mut self, tool: MarkdownTool) {
        self.click(("markdown-tool", place(tool)));
    }

    fn heard(&mut self) -> Vec<MarkdownEvent> {
        self.view
            .update(self.cx, |screen, _| std::mem::take(&mut screen.heard))
    }

    fn result(&mut self) -> Vec<String> {
        self.cx.update(|window, _| {
            let shown = texts(window);
            let shown = shown.iter().map(|text| text.text().replace('\u{200b}', ""));
            shown.collect()
        })
    }

    fn focused(&mut self) -> Option<String> {
        self.cx.update(|window, _| {
            let elements = window.elements();
            let focused = elements.iter().filter(|one| one.focused() == Some(true));
            let mut names = focused.filter_map(|one| one.label().map(str::to_owned));
            names.next_back()
        })
    }

    fn is_writing(&mut self) -> bool {
        let editor = self
            .view
            .read_with(self.cx, |screen, _| screen.editor.clone());
        self.cx
            .update(|window, cx| editor.focus_handle(cx).is_focused(window))
    }
}

fn place(tool: MarkdownTool) -> usize {
    let mut tools = MarkdownTool::ALL.iter();
    tools
        .position(|one| *one == tool)
        .expect("every tool is in the list")
}

struct Case {
    tool: MarkdownTool,
    with_a_selection: &'static str,
    without_one: &'static str,
}

const CASES: [Case; 11] = [
    Case {
        tool: MarkdownTool::Heading,
        with_a_selection: "# say word now\nnext",
        without_one: "# say word now\nnext",
    },
    Case {
        tool: MarkdownTool::Bold,
        with_a_selection: "say **word** now\nnext",
        without_one: "say **text**word now\nnext",
    },
    Case {
        tool: MarkdownTool::Italic,
        with_a_selection: "say *word* now\nnext",
        without_one: "say *text*word now\nnext",
    },
    Case {
        tool: MarkdownTool::Code,
        with_a_selection: "say `word` now\nnext",
        without_one: "say `code`word now\nnext",
    },
    Case {
        tool: MarkdownTool::Bullets,
        with_a_selection: "- say word now\nnext",
        without_one: "- say word now\nnext",
    },
    Case {
        tool: MarkdownTool::Numbers,
        with_a_selection: "1. say word now\nnext",
        without_one: "1. say word now\nnext",
    },
    Case {
        tool: MarkdownTool::Checklist,
        with_a_selection: "- [ ] say word now\nnext",
        without_one: "- [ ] say word now\nnext",
    },
    Case {
        tool: MarkdownTool::Quote,
        with_a_selection: "> say word now\nnext",
        without_one: "> say word now\nnext",
    },
    Case {
        tool: MarkdownTool::Link,
        with_a_selection: "say [word](https://) now\nnext",
        without_one: "say [text](https://)word now\nnext",
    },
    Case {
        tool: MarkdownTool::Table,
        with_a_selection: "say word now\n\n| Name | Meaning |\n| --- | --- |\n|  |  |\n\nnext",
        without_one: "say word now\n\n| Name | Meaning |\n| --- | --- |\n|  |  |\n\nnext",
    },
    Case {
        tool: MarkdownTool::CodeBlock,
        with_a_selection: "```\nsay word now\n```\nnext",
        without_one: "say word now\n\n```\n\n```\n\nnext",
    },
];

const TEXT: &str = "say word now\nnext";

fn check_one_undo_step(
    page: &mut Page<'_, Screen>,
    selected: Range<usize>,
    wanted: &str,
    act: impl FnOnce(&mut Page<'_, Screen>),
) {
    page.start(TEXT, selected.clone());
    page.heard();
    act(page);
    assert_eq!(page.text(), wanted);
    assert_eq!(page.heard(), [MarkdownEvent::Changed]);
    assert!(page.is_writing(), "the next letter goes into the text");
    let after = page.selected();
    page.press("cmd-z");
    assert_eq!(page.text(), TEXT, "one step takes it all back");
    assert_eq!(page.selected(), selected);
    page.press("cmd-shift-z");
    assert_eq!(page.text(), wanted);
    assert_eq!(page.selected(), after);
}

#[gpui_kit::test]
fn every_button_works_with_and_without_a_selection_in_one_undo_step(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    for case in CASES {
        check_one_undo_step(&mut page, 4..8, case.with_a_selection, |page| {
            page.click_tool(case.tool);
        });
        check_one_undo_step(&mut page, 4..4, case.without_one, |page| {
            page.click_tool(case.tool);
        });
    }
}

#[gpui_kit::test]
fn every_shortcut_works_with_and_without_a_selection_in_one_undo_step(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    let keys = [
        ("cmd-b", MarkdownTool::Bold),
        ("cmd-i", MarkdownTool::Italic),
        ("cmd-e", MarkdownTool::Code),
        ("cmd-k", MarkdownTool::Link),
    ];
    for (key, tool) in keys {
        let case = &CASES[place(tool)];
        check_one_undo_step(&mut page, 4..8, case.with_a_selection, |page| {
            page.press(key);
        });
        check_one_undo_step(&mut page, 4..4, case.without_one, |page| page.press(key));
    }
}

#[gpui_kit::test]
fn typing_before_and_after_a_button_are_steps_of_their_own(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    page.start("", 0..0);
    page.write("a");
    page.press("cmd-b");
    page.write("b");
    assert_eq!(page.text(), "a**b**");
    page.press("cmd-z");
    assert_eq!(page.text(), "a**text**");
    page.press("cmd-z");
    assert_eq!(page.text(), "a");
    page.press("cmd-z");
    assert_eq!(page.text(), "");
}

#[gpui_kit::test]
fn a_shortcut_of_the_app_waits_while_the_text_has_the_focus(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys([KeyBinding::new("cmd-b", OfTheApp, None)]));
    let mut page = page(cx, "");
    page.start(TEXT, 4..8);
    page.press("cmd-b");
    assert_eq!(page.text(), CASES[1].with_a_selection);
    let of_the_app =
        |page: &mut Page<'_, Screen>| page.view.read_with(page.cx, |screen, _| screen.of_the_app);
    page.press("cmd-z");
    page.press("escape");
    page.press("shift-tab");
    while page.focused().as_deref() != Some("Heading") {
        page.press("shift-tab");
    }
    page.press("cmd-b");
    assert_eq!(page.text(), CASES[1].with_a_selection, "from the toolbar");
    assert_eq!(of_the_app(&mut page), 0);
    page.show(MarkdownPanes::Result);
    page.click("docs-result");
    page.press("cmd-b");
    assert_eq!(
        page.text(),
        CASES[1].with_a_selection,
        "the text is not shown"
    );
    assert_eq!(of_the_app(&mut page), 1);
    let before = page.text();
    page.press("cmd-i");
    assert_eq!(
        page.text(),
        before,
        "nothing edits a text that is not shown"
    );
}

#[gpui_kit::test]
fn the_keys_of_the_tools_leave_the_find_box_alone(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys([KeyBinding::new("cmd-b", OfTheApp, None)]));
    let mut page = page(cx, "");
    page.start(TEXT, 4..8);
    page.press("cmd-f");
    assert!(!page.is_writing(), "the find box has the focus");
    for key in ["cmd-b", "cmd-i", "cmd-e", "cmd-k"] {
        page.press(key);
        assert_eq!(page.text(), TEXT, "{key}");
    }
    assert!(!page.is_writing(), "the focus stays");
    let of_the_app = page.view.read_with(page.cx, |screen, _| screen.of_the_app);
    assert_eq!(of_the_app, 1, "cmd-b is the app's there");
}

#[gpui_kit::test]
fn the_toolbar_is_one_stop_with_arrows_inside(cx: &mut TestAppContext) {
    let mut page = page(cx, TEXT);
    page.press("tab");
    assert_eq!(page.focused().as_deref(), Some("Heading"));
    for (key, wanted) in [
        ("right", "Bold"),
        ("right", "Italic"),
        ("end", "Code block"),
        ("right", "Heading"),
        ("left", "Code block"),
        ("home", "Heading"),
        ("right", "Bold"),
    ] {
        page.press(key);
        assert_eq!(page.focused().as_deref(), Some(wanted), "{key}");
    }
    page.press("tab");
    assert_eq!(page.focused().as_deref(), Some("Write"), "past the toolbar");
    page.press("shift-tab");
    assert_eq!(page.focused().as_deref(), Some("Bold"), "back where it was");
    page.press("enter");
    assert!(page.is_writing());
    assert!(page.text().contains("**text**"));
}

#[gpui_kit::test]
fn every_tool_is_reached_and_pressed_with_the_keyboard(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    for (index, case) in CASES.iter().enumerate() {
        page.start(TEXT, 4..8);
        page.press("escape");
        page.press("shift-tab");
        for _ in 0..3 {
            if page.focused().as_deref() == Some("Write") {
                break;
            }
            page.press("shift-tab");
        }
        page.press("shift-tab");
        page.press("home");
        for _ in 0..index {
            page.press("right");
        }
        page.press("space");
        assert_eq!(page.text(), case.with_a_selection, "{:?}", case.tool);
        assert!(page.is_writing());
    }
}

#[gpui_kit::test]
fn the_three_panes_are_picked_and_show_the_newest_text(cx: &mut TestAppContext) {
    let mut page = page(cx, "# Title\n\nold");
    assert!(page.is_shown("docs-tools"));
    assert!(!page.is_shown("docs-result"));
    page.start("# Title\n\nnew", 12..12);
    page.write("er");
    page.heard();
    page.click(("switch", 1usize));
    assert_eq!(
        page.heard(),
        [MarkdownEvent::PanesPicked(MarkdownPanes::SideBySide)]
    );
    assert!(page.is_shown("docs-tools") && page.is_shown("docs-result"));
    assert!(page.result().contains(&"newer".to_owned()));
    page.editor(|editor, window, cx| editor.focus(window, cx));
    page.press("cmd-down");
    page.write("!");
    assert!(page.result().contains(&"newer!".to_owned()));
    page.press("cmd-z");
    page.press("backspace");
    page.settle();
    let text = page.text();
    assert!(
        page.result()
            .contains(&text["# Title\n\n".len()..].to_owned())
    );
    page.click(("switch", 2usize));
    assert!(!page.is_shown("docs-tools") && page.is_shown("docs-result"));
    assert!(page.result().contains(&"Title".to_owned()));
    page.press("left");
    page.press("left");
    assert_eq!(page.read(|editor, _| editor.panes()), MarkdownPanes::Write);
    assert_eq!(page.text(), text);
}

#[gpui_kit::test]
fn everything_stays_in_its_place_at_every_width(cx: &mut TestAppContext) {
    let mut page = page(cx, "# Title\n\ntext");
    for (width, height) in [
        (900., 624.),
        (640., 400.),
        (639., 400.),
        (420., 300.),
        (330., 300.),
    ] {
        page.size(width, height);
        for panes in SWITCH {
            page.show(panes);
            let whole = page.bounds("docs");
            let done = page.bounds("docs-done");
            assert!(done.right() <= px(width), "{width}: {done:?}");
            assert!(whole.bottom() <= px(height), "{width}");
            if panes != MarkdownPanes::Result {
                let tools = page.bounds("docs-tools");
                assert_eq!(tools.top() > done.bottom(), width < 640., "{width}");
                let last = page.bounds(("markdown-tool", 10usize));
                assert!(last.right() <= px(width), "{width}: {last:?}");
            }
            if panes == MarkdownPanes::SideBySide {
                let source = page.read(|editor, cx| {
                    let code = editor.code().read(cx);
                    code.editor().read(cx).input_bounds()
                });
                let result = page.bounds("docs-result");
                let is_stacked = result.top() >= source.bottom();
                assert_eq!(is_stacked, width < 540., "{width}");
                assert!(source.size.height > px(40.) && result.size.height > px(40.));
            }
        }
    }
}

#[gpui_kit::test]
fn thai_is_typed_and_formatted_letter_by_letter(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    page.start("", 0..0);
    for letter in "ที่อยู่ร้าน กุ้ง".chars() {
        page.write(&letter.to_string());
    }
    assert_eq!(page.text(), "ที่อยู่ร้าน กุ้ง");
    page.press("alt-shift-left");
    let selected = page.selected();
    assert!(!selected.is_empty());
    let words = page.text()[selected].to_owned();
    page.press("cmd-b");
    assert!(page.text().ends_with(&format!("**{words}**")));
    page.press("cmd-b");
    assert_eq!(page.text(), "ที่อยู่ร้าน กุ้ง");
}

#[gpui_kit::test]
fn words_put_into_the_text_have_no_marks_of_the_screen(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    page.cx.update(|_, cx| {
        let thai = LanguageCode::parse("th").expect("a code");
        speak(Language::of(&thai), cx);
    });
    for tool in MarkdownTool::ALL {
        page.start("", 0..0);
        page.click_tool(tool);
        assert!(!page.text().contains('\u{200b}'), "{tool:?}");
        assert!(!page.text().is_empty());
    }
}

#[gpui_kit::test]
fn the_text_comes_back_byte_for_byte(cx: &mut TestAppContext) {
    let texts = [
        "# a\r\n\r\n- b\t\r\n",
        "a  \nb\\\n\n\n",
        "\u{feff}# a\n",
        "no end",
        "ไทย\u{200b}แลนด์ \u{2028} é e\u{301} \u{a0}|\n",
        "\n\n\n",
        "a\rb\n",
        "",
    ];
    let mut page = page(cx, texts[0]);
    assert_eq!(page.text(), texts[0]);
    for text in texts {
        page.start(text, 0..0);
        for panes in SWITCH {
            page.show(panes);
            assert_eq!(page.text(), text);
        }
        page.show(MarkdownPanes::Write);
        page.editor(|editor, window, cx| editor.press(MarkdownTool::Quote, window, cx));
        assert_ne!(page.text(), text);
        page.press("cmd-z");
        assert_eq!(page.text(), text, "{text:?}");
    }
}

#[gpui_kit::test]
fn a_long_text_shows_its_result_a_little_later(cx: &mut TestAppContext) {
    let line = "A line of the docs with ภาษาไทย in it\n\n";
    let long = line.repeat(200 * 1024 / line.len());
    let mut page = page(cx, long.clone());
    page.show(MarkdownPanes::SideBySide);
    page.editor(|editor, window, cx| editor.focus(window, cx));
    page.press("cmd-up");
    page.write("First ");
    assert!(!page.result().iter().any(|text| text.starts_with("First")));
    page.cx.executor().advance_clock(Duration::from_millis(200));
    page.settle();
    page.settle();
    let wanted = format!("First {}", line.trim_end());
    assert!(page.result().contains(&wanted));
    assert_eq!(page.text(), format!("First {long}"));
}

#[gpui_kit::test]
fn the_status_and_the_events_are_told(cx: &mut TestAppContext) {
    let mut page = page(cx, "[site](https://a.test/b)");
    let says = |page: &mut Page<'_, Screen>, words: &str| {
        page.result().iter().any(|text| text.contains(words))
    };
    assert!(says(&mut page, "Pirap warns before it saves a credential"));
    assert!(!says(&mut page, "Saved") && !says(&mut page, "Not saved"));
    page.editor(|editor, _, cx| editor.set_status(Some(MarkdownStatus::NotSaved), cx));
    assert!(says(&mut page, "Not saved. Press ⌘S to save"));
    page.editor(|editor, _, cx| editor.set_status(Some(MarkdownStatus::Saved), cx));
    assert!(says(&mut page, "Saved") && !says(&mut page, "Not saved"));
    page.click("docs-done");
    assert_eq!(page.heard(), [MarkdownEvent::DonePressed]);
    page.show(MarkdownPanes::Result);
    let link = page.cx.update(|window, _| {
        let shown = texts(window);
        let found = shown.iter().find(|text| text.text() == "site");
        found.map(|text| text.bounds())
    });
    let link = link.expect("the link is shown");
    let link = gpui_kit::point(link.left() + px(4.), common::middle(link).y);
    page.cx.simulate_click(link, gpui_kit::Modifiers::default());
    page.settle();
    assert_eq!(
        page.heard(),
        [MarkdownEvent::LinkPressed("https://a.test/b".into())]
    );
}

#[gpui_kit::test]
fn every_control_says_what_it_is(cx: &mut TestAppContext) {
    let mut page = page(cx, "");
    page.show(MarkdownPanes::SideBySide);
    let label = |page: &mut Page<'_, Screen>, id: &'static str| {
        page.cx
            .update(|window, _| window.find(id).label().map(str::to_owned))
    };
    assert_eq!(
        label(&mut page, "docs-tools").as_deref(),
        Some("Markdown formatting")
    );
    assert_eq!(label(&mut page, "docs-done").as_deref(), Some("Done"));
    assert_eq!(
        label(&mut page, "docs-result").as_deref(),
        Some("Preview of the docs")
    );
    let names: Vec<String> = (0..11)
        .filter_map(|index: usize| {
            let button = ("markdown-tool", index);
            page.cx
                .update(|window, _| window.find(button).label().map(str::to_owned))
        })
        .collect();
    assert_eq!(names.len(), 11);
    assert_eq!(names[6], "Checklist");
}

#[gpui_kit::test]
fn cmd_k_in_the_text_makes_a_link_and_leaves_the_search_of_the_app_closed(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys([KeyBinding::new("cmd-k", OfTheApp, None)]));
    let mut page = page(cx, "");
    page.start(TEXT, 4..8);
    page.press("cmd-k");
    assert_ne!(page.text(), TEXT);
    assert!(page.text().contains("]("), "{}", page.text());
    let of_the_app = page.view.read_with(page.cx, |screen, _| screen.of_the_app);
    assert_eq!(of_the_app, 0);
}
