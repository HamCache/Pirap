use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt as _};
use gpui_kit::{App, Result, SharedString, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemLabelDetails, CompletionResponse,
    CompletionTextEdit, Documentation, TextEdit,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub label: SharedString,
    pub kind: SharedString,
    pub about: SharedString,
    pub insert: SharedString,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Suggestions {
    pub replaces: Range<usize>,
    pub items: Vec<Suggestion>,
}

type Suggest = dyn Fn(&str, usize, &App) -> Suggestions;

pub(super) struct Suggester(pub(super) Rc<Suggest>);

fn item(suggestion: Suggestion, range: lsp_types::Range, typed: &str) -> CompletionItem {
    let kind = suggestion.kind.to_string();
    let about = suggestion.about.to_string();
    CompletionItem {
        label: suggestion.label.to_string(),
        label_details: (!kind.is_empty()).then_some(CompletionItemLabelDetails {
            detail: None,
            description: Some(kind),
        }),
        documentation: (!about.is_empty()).then_some(Documentation::String(about)),
        filter_text: Some(typed.to_owned()),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
            range,
            new_text: suggestion.insert.to_string(),
        })),
        ..CompletionItem::default()
    }
}

impl CompletionProvider for Suggester {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let written = text.to_string();
        let Suggestions { replaces, items } = (self.0)(&written, offset, cx);
        let typed = written.get(replaces.clone()).unwrap_or_default();
        let range = lsp_types::Range::new(
            text.offset_to_position(replaces.start),
            text.offset_to_position(replaces.end),
        );
        let items = items.into_iter().map(|one| item(one, range, typed));
        Task::ready(Ok(CompletionResponse::Array(items.collect())))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        let typed = new_text.chars().next_back();
        typed.is_some_and(|character| {
            character.is_alphanumeric() || matches!(character, '_' | '.' | '{' | '$')
        })
    }
}
