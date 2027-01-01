use gpui_kit::App;
use pirap_components::Choice;
use pirap_domain::Snippet;
use pirap_text::Msg;

fn choice(snippet: Snippet, cx: &App) -> Choice<Option<Snippet>> {
    let (title, about) = match snippet {
        Snippet::Status => (
            Msg::ScriptSnippetStatus,
            "pm.response.to.have.status(200)".into(),
        ),
        Snippet::ResponseTime => (Msg::ScriptSnippetTime, Msg::ScriptSnippetTimeAbout.text(cx)),
        Snippet::JsonValue => (Msg::ScriptSnippetJson, Msg::ScriptSnippetJsonAbout.text(cx)),
        Snippet::SaveToEnvironment => (Msg::ScriptSnippetSave, "pm.environment.set".into()),
        Snippet::Header => (
            Msg::ScriptSnippetHeader,
            Msg::ScriptSnippetHeaderAbout.text(cx),
        ),
        Snippet::SendRequest => (Msg::ScriptSnippetSend, "pm.sendRequest".into()),
    };
    Choice::new(Some(snippet), title.text(cx), about)
}

pub(super) fn choices(cx: &App) -> Vec<Choice<Option<Snippet>>> {
    let closed = Choice::new(
        None,
        Msg::ScriptInsert.text(cx),
        Msg::ScriptInsertAbout.text(cx),
    );
    let snippets = Snippet::ALL.into_iter().map(|one| choice(one, cx));
    std::iter::once(closed).chain(snippets).collect()
}
