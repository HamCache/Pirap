use gpui_kit::component::input::{CompletionProvider, Rope};
use gpui_kit::{App, Result, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit, Documentation,
    Position, Range, TextEdit,
};

pub const SAMPLE: &str = "const order = pm.response.json();

pm.test(\"order created\", () => {
  pm.expect(pm.response.code).to.equal(201);
});
pm.environment.set(\"order_id\", order.id);
";

struct Member {
    path: &'static str,
    kind: &'static str,
    help: &'static str,
}

const fn member(path: &'static str, kind: &'static str, help: &'static str) -> Member {
    Member { path, kind, help }
}

const MEMBERS: &[Member] = &[
    member(
        "pm.response",
        "object",
        "This request's response. Only available in Post-response.",
    ),
    member("pm.response.json()", "any", "Parses the body as JSON."),
    member("pm.response.code", "number", "The HTTP status code."),
    member(
        "pm.response.responseTime",
        "number",
        "Milliseconds until the last byte.",
    ),
    member("pm.request", "object", "The request that is sent."),
    member(
        "pm.environment.get()",
        "any",
        "Reads a value of the Environment.",
    ),
    member(
        "pm.environment.set()",
        "void",
        "Sets a value of the Environment.",
    ),
    member("pm.expect()", "Assertion", "Starts an assertion."),
    member("pm.test()", "void", "Names and runs a test."),
];

pub fn path_before(text: &str, offset: usize) -> &str {
    let head = &text[..offset];
    let start = head
        .char_indices()
        .rev()
        .take_while(|(_, ch)| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '$'))
        .last()
        .map_or(offset, |(index, _)| index);
    &head[start..]
}

fn position(text: &str, offset: usize) -> Position {
    let head = &text[..offset];
    let line_start = head.rfind('\n').map_or(0, |index| index + 1);
    let line = head.matches('\n').count();
    let character = head[line_start..].encode_utf16().count();
    Position::new(
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(character).unwrap_or(u32::MAX),
    )
}

pub fn suggestions(text: &str, offset: usize) -> Vec<CompletionItem> {
    let typed = path_before(text, offset);
    if !typed.starts_with("pm.") {
        return Vec::new();
    }
    let range = Range::new(position(text, offset - typed.len()), position(text, offset));
    MEMBERS
        .iter()
        .filter(|member| member.path.starts_with(typed) && member.path != typed)
        .map(|member| CompletionItem {
            label: member.path.to_owned(),
            filter_text: Some(typed.to_owned()),
            detail: Some(member.kind.to_owned()),
            documentation: Some(Documentation::String(member.help.to_owned())),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: member.path.to_owned(),
            })),
            ..CompletionItem::default()
        })
        .collect()
}

pub struct PmCompletions;

impl CompletionProvider for PmCompletions {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        Task::ready(Ok(CompletionResponse::Array(suggestions(
            &text.to_string(),
            offset,
        ))))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        new_text
            .chars()
            .next_back()
            .is_some_and(|ch| ch == '.' || ch.is_ascii_alphabetic())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(text: &str) -> Vec<String> {
        suggestions(text, text.len())
            .into_iter()
            .map(|item| item.label)
            .collect()
    }

    #[test]
    fn offers_the_four_response_members_of_the_draft() {
        assert_eq!(
            labels("pm.res"),
            [
                "pm.response",
                "pm.response.json()",
                "pm.response.code",
                "pm.response.responseTime"
            ]
        );
    }

    #[test]
    fn stays_quiet_outside_pm() {
        assert!(labels("order.res").is_empty());
        assert!(labels("pm").is_empty());
    }

    #[test]
    fn edit_range_counts_utf16_after_thai_text() {
        let text = "// ที่อยู่\n\"น้ำ🕊\"; pm.res";
        let items = suggestions(text, text.len());
        let Some(CompletionTextEdit::Edit(edit)) = &items[0].text_edit else {
            panic!("a completion must carry a text edit");
        };
        assert_eq!(edit.range.start, Position::new(1, 9));
        assert_eq!(edit.range.end, Position::new(1, 15));
    }
}
