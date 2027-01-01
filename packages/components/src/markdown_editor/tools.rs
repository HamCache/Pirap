use gpui_kit::{App, Global, KeyBinding, SharedString, actions};
use pirap_icons::Icon;
use pirap_text::{Msg, without_word_ends};

use super::edits::Samples;

actions!(pirap_markdown, [MakeBold, MakeItalic, MakeCode, MakeALink]);

pub(super) const CONTEXT: &str = "PirapMarkdown";
const IN_THE_TEXT: &str = "PirapMarkdown > Input";

struct KeysAreBound;

impl Global for KeysAreBound {}

pub(super) fn bind_keys(cx: &mut App) {
    if cx.has_global::<KeysAreBound>() {
        return;
    }
    cx.set_global(KeysAreBound);
    for place in [CONTEXT, IN_THE_TEXT] {
        cx.bind_keys([
            KeyBinding::new("cmd-b", MakeBold, Some(place)),
            KeyBinding::new("cmd-i", MakeItalic, Some(place)),
            KeyBinding::new("cmd-e", MakeCode, Some(place)),
            KeyBinding::new("cmd-k", MakeALink, Some(place)),
        ]);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownTool {
    Heading,
    Bold,
    Italic,
    Code,
    Bullets,
    Numbers,
    Checklist,
    Quote,
    Link,
    Table,
    CodeBlock,
}

impl MarkdownTool {
    pub const ALL: [Self; 11] = [
        Self::Heading,
        Self::Bold,
        Self::Italic,
        Self::Code,
        Self::Bullets,
        Self::Numbers,
        Self::Checklist,
        Self::Quote,
        Self::Link,
        Self::Table,
        Self::CodeBlock,
    ];

    pub(super) fn starts_a_group(self) -> bool {
        matches!(self, Self::Bullets | Self::Link)
    }

    pub(super) fn icon(self) -> Icon {
        match self {
            Self::Heading => Icon::Heading,
            Self::Bold => Icon::Bold,
            Self::Italic => Icon::Italic,
            Self::Code => Icon::InlineCode,
            Self::Bullets => Icon::Bullets,
            Self::Numbers => Icon::Numbers,
            Self::Checklist => Icon::Checklist,
            Self::Quote => Icon::Quote,
            Self::Link => Icon::Link,
            Self::Table => Icon::Table,
            Self::CodeBlock => Icon::CodeBlock,
        }
    }

    pub(super) fn name(self) -> Msg {
        match self {
            Self::Heading => Msg::MarkdownHeading,
            Self::Bold => Msg::MarkdownBold,
            Self::Italic => Msg::MarkdownItalic,
            Self::Code => Msg::MarkdownCode,
            Self::Bullets => Msg::MarkdownBullets,
            Self::Numbers => Msg::MarkdownNumbers,
            Self::Checklist => Msg::MarkdownChecklist,
            Self::Quote => Msg::MarkdownQuote,
            Self::Link => Msg::MarkdownLink,
            Self::Table => Msg::MarkdownTable,
            Self::CodeBlock => Msg::MarkdownCodeBlock,
        }
    }

    pub(super) fn tip(self, cx: &App) -> SharedString {
        let name = self.name().text(cx);
        match self {
            Self::Bold => format!("{name} ⌘B").into(),
            Self::Italic => format!("{name} ⌘I").into(),
            Self::Code => format!("{name} ⌘E").into(),
            Self::Link => format!("{name} ⌘K").into(),
            Self::Heading
            | Self::Bullets
            | Self::Numbers
            | Self::Checklist
            | Self::Quote
            | Self::Table
            | Self::CodeBlock => name,
        }
    }
}

pub(super) fn samples(cx: &App) -> Samples {
    let typed = |message: Msg| without_word_ends(&message.text(cx)).to_string();
    Samples {
        text: typed(Msg::MarkdownTextHere),
        code: typed(Msg::MarkdownCodeHere),
        name: typed(Msg::MarkdownNameHere),
        meaning: typed(Msg::MarkdownMeaningHere),
    }
}
