use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable as _, FontWeight, KeyDownEvent, Role, SharedString,
    Window, canvas, div, px, relative,
};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::tools::{CONTEXT, MakeALink, MakeBold, MakeCode, MakeItalic};
use super::{MarkdownEditor, MarkdownEvent, MarkdownPanes, MarkdownStatus, MarkdownTool};
use crate::{
    Button, CodeEditor, MarkdownView, Named as _, Press, SplitPanes, Switch, SwitchChoice, dot,
    tip, words,
};

const TWO_ROWS_UNDER: f32 = 640.;
const STACKED_UNDER: f32 = 540.;
const SWITCH_WIDTH: f32 = 210.;
const TOOL: f32 = 30.;

fn next_tool(key: &str, current: usize) -> Option<usize> {
    let count = MarkdownTool::ALL.len();
    match key {
        "right" => Some((current + 1) % count),
        "left" => Some((current + count - 1) % count),
        "home" => Some(0),
        "end" => Some(count - 1),
        _ => None,
    }
}

impl MarkdownEditor {
    fn id_of(&self, part: &str) -> SharedString {
        format!("{}-{part}", self.id).into()
    }

    fn walk(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if held.modified() {
            return;
        }
        let Some(next) = next_tool(&event.keystroke.key, self.current_tool) else {
            return;
        };
        self.current_tool = next;
        self.tools[next].focus(window, cx);
        cx.stop_propagation();
        cx.notify();
    }

    fn shortcut(&mut self, tool: MarkdownTool, window: &mut Window, cx: &mut Context<Self>) {
        let is_in_the_text = self.text.focus_handle(cx).is_focused(window);
        let is_in_the_toolbar = self.tools.iter().any(|one| one.is_focused(window));
        if is_in_the_text || is_in_the_toolbar {
            self.press(tool, window, cx);
        } else {
            cx.propagate();
        }
    }

    fn tool(&self, index: usize, tool: MarkdownTool, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let button = Press::new(("markdown-tool", index), tool.name().text(cx))
            .focus(&self.tools[index])
            .tab_stop(index == self.current_tool)
            .radius(7.)
            .ring_inside()
            .flex_none()
            .size(px(TOOL))
            .text_color(tokens.ink)
            .hover(|style| style.bg(tokens.tint))
            .tooltip(tip(tool.tip(cx)))
            .on_click(cx.listener(move |editor, _, window, cx| {
                editor.current_tool = index;
                editor.press(tool, window, cx);
            }))
            .child(tool.icon().sized(17.).text_color(tokens.ink));
        let line = tool.starts_a_group().then(|| {
            div()
                .flex_none()
                .w(px(1.))
                .h(px(18.))
                .mx(px(6.))
                .bg(tokens.line)
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .children(line)
            .child(button)
            .into_any_element()
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let tools = MarkdownTool::ALL.into_iter().enumerate();
        let tools: Vec<AnyElement> = tools
            .map(|(index, tool)| self.tool(index, tool, cx))
            .collect();
        div()
            .id(self.id_of("tools"))
            .test_support()
            .role(Role::Toolbar)
            .named(Msg::MarkdownToolbar.text(cx))
            .on_key_down(cx.listener(Self::walk))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(2.))
            .children(tools)
            .into_any_element()
    }

    fn switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let choice = |value, name: Msg| SwitchChoice {
            value,
            name: name.text(cx),
        };
        let choices = vec![
            choice(MarkdownPanes::Write, Msg::MarkdownWrite),
            choice(MarkdownPanes::SideBySide, Msg::MarkdownSplit),
            choice(MarkdownPanes::Result, Msg::MarkdownPreview),
        ];
        let editor = cx.entity();
        let switch = Switch::new(
            self.id_of("panes"),
            Msg::MarkdownView.text(cx),
            choices,
            self.panes,
            move |panes, _, cx| editor.update(cx, |editor, cx| editor.pick(*panes, cx)),
        );
        div()
            .flex()
            .flex_none()
            .w(px(SWITCH_WIDTH))
            .child(switch)
            .into_any_element()
    }

    fn done(&self, cx: &mut Context<Self>) -> AnyElement {
        Button::new(self.id_of("done"), Msg::MarkdownDone.text(cx))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(MarkdownEvent::DonePressed)))
            .into_any_element()
    }

    fn head(&self, is_narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let has_tools = self.panes != MarkdownPanes::Result;
        let toolbar = has_tools.then(|| self.toolbar(cx));
        let (switch, done) = (self.switch(cx), self.done(cx));
        let row = || div().flex().w_full().items_center().gap(px(12.));
        let space = || div().flex_1();
        let head = div()
            .flex()
            .flex_none()
            .flex_col()
            .w_full()
            .gap(px(8.))
            .px(px(14.))
            .py(px(7.))
            .border_b_1()
            .border_color(tokens(cx).line);
        if is_narrow {
            head.child(row().child(switch).child(space()).child(done))
                .children(toolbar)
        } else {
            let tools = div().flex_1().min_w_0().children(toolbar);
            head.child(row().child(tools).child(switch).child(done))
        }
        .into_any_element()
    }

    fn source(&self, cx: &App) -> AnyElement {
        div()
            .size_full()
            .min_h_0()
            .bg(tokens(cx).sunk)
            .child(CodeEditor::new(
                self.id_of("source"),
                self.label.clone(),
                &self.text,
            ))
            .into_any_element()
    }

    fn result(&self, cx: &mut Context<Self>) -> AnyElement {
        let editor = cx.weak_entity();
        let result = MarkdownView::new(
            self.id_of("result"),
            Msg::MarkdownPreviewLabel.text(cx),
            self.result.clone(),
            move |url, _, cx| {
                let pressed = MarkdownEvent::LinkPressed(url.to_owned().into());
                let _ = editor.update(cx, |_, cx| cx.emit(pressed));
            },
        )
        .scrolls();
        div().size_full().min_h_0().child(result).into_any_element()
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        match self.panes {
            MarkdownPanes::Write => self.source(cx),
            MarkdownPanes::Result => self.result(cx),
            MarkdownPanes::SideBySide => {
                let (source, result) = (self.source(cx), self.result(cx));
                SplitPanes::new(
                    self.id_of("split"),
                    self.label.clone(),
                    &self.split,
                    source,
                    result,
                )
                .stacked_under(STACKED_UNDER)
                .widths_at_least(200., 200.)
                .heights_at_least(80., 80.)
                .into_any_element()
            }
        }
    }

    fn foot(&self, cx: &App) -> AnyElement {
        let tokens = tokens(cx);
        let status = self.status.map(|status| {
            let (mark, ink, message) = match status {
                MarkdownStatus::NotSaved => (
                    dot(cx).into_any_element(),
                    tokens.amber,
                    Msg::MarkdownNotSaved,
                ),
                MarkdownStatus::Saved => (
                    Icon::Check
                        .sized(14.)
                        .text_color(tokens.green)
                        .into_any_element(),
                    tokens.green,
                    Msg::MarkdownSaved,
                ),
            };
            div()
                .id(self.id_of("status"))
                .role(Role::Status)
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(ink)
                .font_weight(FontWeight::SEMIBOLD)
                .child(mark)
                .child(words(message.text(cx)))
        });
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .w_full()
            .items_center()
            .gap_x(px(14.))
            .gap_y(px(4.))
            .px(px(16.))
            .py(px(6.))
            .border_t_1()
            .border_color(tokens.line)
            .text_size(px(12.))
            .text_color(tokens.muted)
            .children(status)
            .child(words(Msg::MarkdownWarns.text(cx)))
            .into_any_element()
    }

    fn whole(&mut self, is_narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let can_edit = self.panes != MarkdownPanes::Result;
        div()
            .id(self.id.clone())
            .test_support()
            .flex()
            .flex_col()
            .size_full()
            .when(can_edit, |frame| {
                frame
                    .key_context(CONTEXT)
                    .on_action(cx.listener(|editor, _: &MakeBold, window, cx| {
                        editor.shortcut(MarkdownTool::Bold, window, cx);
                    }))
                    .on_action(cx.listener(|editor, _: &MakeItalic, window, cx| {
                        editor.shortcut(MarkdownTool::Italic, window, cx);
                    }))
                    .on_action(cx.listener(|editor, _: &MakeCode, window, cx| {
                        editor.shortcut(MarkdownTool::Code, window, cx);
                    }))
                    .on_action(cx.listener(|editor, _: &MakeALink, window, cx| {
                        editor.shortcut(MarkdownTool::Link, window, cx);
                    }))
            })
            .child(self.head(is_narrow, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .child(self.body(cx)),
            )
            .child(self.foot(cx))
            .into_any_element()
    }
}

fn by_width(editor: Entity<MarkdownEditor>) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let is_narrow = bounds.size.width < px(TWO_ROWS_UNDER);
            let mut whole = editor.update(cx, |editor, cx| editor.whole(is_narrow, cx));
            whole.prepaint_as_root(bounds.origin, bounds.size.map(Into::into), window, cx);
            whole
        },
        |_, mut whole, window, cx| whole.paint(window, cx),
    )
    .w_full()
    .h(relative(1.))
}

impl Render for MarkdownEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(by_width(cx.entity()))
    }
}
