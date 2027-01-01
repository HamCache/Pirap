mod edits;
mod tools;
mod view;

use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Task,
    Window,
};

pub use tools::MarkdownTool;

use crate::{CodeEvent, CodeLanguage, CodeText, Split, SplitShares};
use tools::{bind_keys, samples};

const SHOWN_AT_ONCE: usize = 32 * 1024;
const RESULT_WAITS: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkdownPanes {
    #[default]
    Write,
    SideBySide,
    Result,
}

impl MarkdownPanes {
    fn has_a_result(self) -> bool {
        self != Self::Write
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownStatus {
    NotSaved,
    Saved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownEvent {
    Changed,
    PanesPicked(MarkdownPanes),
    DonePressed,
    LinkPressed(SharedString),
}

pub struct MarkdownEditor {
    id: SharedString,
    label: SharedString,
    text: Entity<CodeText>,
    panes: MarkdownPanes,
    split: Entity<Split>,
    status: Option<MarkdownStatus>,
    result: SharedString,
    waiting: Option<Task<()>>,
    tools: [FocusHandle; MarkdownTool::ALL.len()],
    current_tool: usize,
    _typing: Subscription,
}

impl EventEmitter<MarkdownEvent> for MarkdownEditor {}

impl Focusable for MarkdownEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

impl MarkdownEditor {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        bind_keys(cx);
        let text = cx.new(|cx| {
            let mut text = CodeText::without_variables(CodeLanguage::Markdown, text, window, cx);
            text.set_line_numbers(false, window, cx);
            text
        });
        let typing = cx.subscribe(&text, |editor, _, event, cx| match event {
            CodeEvent::Changed => editor.heard_a_change(cx),
            CodeEvent::Focused | CodeEvent::Blurred | CodeEvent::CommandEnterPressed => {}
        });
        Self {
            id: id.into(),
            label: label.into(),
            text,
            panes: MarkdownPanes::default(),
            split: cx.new(|cx| Split::new(SplitShares::default(), cx)),
            status: None,
            result: SharedString::default(),
            waiting: None,
            tools: std::array::from_fn(|_| cx.focus_handle()),
            current_tool: 0,
            _typing: typing,
        }
    }

    fn heard_a_change(&mut self, cx: &mut Context<Self>) {
        cx.emit(MarkdownEvent::Changed);
        if !self.panes.has_a_result() {
            return;
        }
        let length = self.text.read(cx).editor().read(cx).text().len();
        if length <= SHOWN_AT_ONCE {
            self.show_the_result(cx);
            return;
        }
        self.waiting = Some(cx.spawn(async move |editor, cx| {
            cx.background_executor().timer(RESULT_WAITS).await;
            let _ = editor.update(cx, |editor, cx| editor.show_the_result(cx));
        }));
    }

    fn show_the_result(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        self.result = self.text(cx);
        cx.notify();
    }

    pub fn text(&self, cx: &App) -> SharedString {
        self.text.read(cx).text(cx)
    }

    pub fn set_text(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.text
            .update(cx, |code, cx| code.set_text(text, window, cx));
        self.show_the_result(cx);
    }

    pub fn code(&self) -> &Entity<CodeText> {
        &self.text
    }

    pub fn split(&self) -> &Entity<Split> {
        &self.split
    }

    pub fn panes(&self) -> MarkdownPanes {
        self.panes
    }

    pub fn set_panes(&mut self, panes: MarkdownPanes, cx: &mut Context<Self>) {
        if self.panes == panes {
            return;
        }
        self.panes = panes;
        self.show_the_result(cx);
    }

    pub fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let label = label.into();
        if self.label != label {
            self.label = label;
            cx.notify();
        }
    }

    pub fn set_status(&mut self, status: Option<MarkdownStatus>, cx: &mut Context<Self>) {
        if self.status != status {
            self.status = status;
            cx.notify();
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.text.update(cx, |text, cx| text.focus(window, cx));
    }

    pub fn press(&mut self, tool: MarkdownTool, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        let samples = samples(cx);
        let state = self.text.read(cx).editor().clone();
        state.update(cx, |state, cx| {
            let selected = state.selected_range();
            let edit = edits::edit(tool, &state.value(), selected, &samples);
            state.begin_undo_group();
            state.replace_ranges([(edit.range, edit.text)], window, cx);
            state.set_selected_range(edit.selected, cx);
            state.end_undo_group();
        });
        cx.notify();
    }

    fn pick(&mut self, panes: MarkdownPanes, cx: &mut Context<Self>) {
        if self.panes != panes {
            self.set_panes(panes, cx);
            cx.emit(MarkdownEvent::PanesPicked(panes));
        }
    }
}
