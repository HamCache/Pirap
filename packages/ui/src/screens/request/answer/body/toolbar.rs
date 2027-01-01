use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Role, SharedString, Toggled, div, px};
use pirap_components::{
    Choice, CodeLanguage, Dropdown, IconButton, Named as _, Press, Switch, SwitchChoice, words,
};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use super::shape::LARGE;
use super::{Body, HoldsBody, Note, Pretty, View};
use crate::screens::environment::model::WriteFailure;
use crate::screens::request::outcome::Got;

const LANGUAGES: [CodeLanguage; 7] = [
    CodeLanguage::Json,
    CodeLanguage::Xml,
    CodeLanguage::Html,
    CodeLanguage::JavaScript,
    CodeLanguage::GraphQl,
    CodeLanguage::Markdown,
    CodeLanguage::Plain,
];

fn language_name<H: HoldsBody>(language: CodeLanguage, cx: &Context<H>) -> SharedString {
    match language {
        CodeLanguage::Json => "JSON".into(),
        CodeLanguage::Xml => "XML".into(),
        CodeLanguage::Html => "HTML".into(),
        CodeLanguage::JavaScript => "JavaScript".into(),
        CodeLanguage::GraphQl => "GraphQL".into(),
        CodeLanguage::Markdown => "Markdown".into(),
        CodeLanguage::Plain => Msg::AnswerPlainText.text(cx),
    }
}

impl Body {
    fn views<H: HoldsBody>(&self, got: &Got, cx: &mut Context<H>) -> AnyElement {
        let choices = [
            (View::Pretty, Msg::AnswerPretty),
            (View::Raw, Msg::AnswerRaw),
            (View::Preview, Msg::AnswerPreview),
        ];
        let choices = choices.map(|(value, name)| SwitchChoice {
            value,
            name: name.text(cx),
        });
        let (screen, got) = (cx.entity(), got.clone());
        let switch = Switch::new(
            "answer-view",
            Msg::AnswerView.text(cx),
            choices.to_vec(),
            self.view,
            move |view: &View, _, cx| {
                screen.update(cx, |screen, cx| {
                    screen.with_body(&got, cx, |body, _| {
                        body.view = *view;
                        body.note = None;
                    });
                });
            },
        );
        div()
            .flex_none()
            .w(px(216.))
            .child(switch)
            .into_any_element()
    }

    fn languages<H: HoldsBody>(&self, got: &Got, cx: &mut Context<H>) -> AnyElement {
        let choices = LANGUAGES
            .map(|language| Choice::new(language, language_name(language, cx), ""))
            .to_vec();
        let (screen, got) = (cx.entity(), got.clone());
        let dropdown = Dropdown::new(
            "answer-language",
            Msg::AnswerLanguage.text(cx),
            choices,
            Some(&self.language),
            move |language: &CodeLanguage, _, cx| {
                screen.update(cx, |screen, cx| {
                    screen.with_body(&got, cx, |body, _| {
                        if body.language != *language {
                            body.language = *language;
                            body.pretty = Pretty::NotAsked;
                            body.note = None;
                        }
                    });
                });
            },
        )
        .compact()
        .into_any_element();
        div()
            .flex_none()
            .w(px(112.))
            .child(dropdown)
            .into_any_element()
    }

    fn wrap_switch<H: HoldsBody>(&self, got: &Got, cx: &mut Context<H>) -> AnyElement {
        let tokens = tokens(cx);
        let code = self.code.read(cx);
        let (is_on, can) = (code.is_wrapped(), code.can_wrap(cx));
        let name = Msg::AnswerWrap.text(cx);
        let (screen, got) = (cx.entity(), got.clone());
        Press::new("answer-wrap", name.clone())
            .disabled(!can)
            .radius(7.)
            .flex_none()
            .h(px(26.))
            .px(px(8.))
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .text_color(if is_on { tokens.accent } else { tokens.muted })
            .when(is_on, |press| press.bg(tokens.switch_on))
            .when(!can, |press| press.opacity(0.5))
            .on_click(move |_, window, cx| {
                screen.update(cx, |screen, cx| {
                    screen.with_body(&got, cx, |body, cx| {
                        body.code.update(cx, |code, cx| {
                            code.set_wrapped(!code.is_wrapped(), window, cx);
                        });
                    });
                });
            })
            .child(words(name))
            .into_any_element()
    }

    fn said<H: HoldsBody>(&self, cx: &Context<H>) -> Option<(SharedString, bool)> {
        let said = match &self.note {
            Some(Note::Copied) => (Msg::AnswerCopied, false),
            Some(Note::Saved(file)) => {
                let path = file.display().to_string();
                (Msg::AnswerSaved { path }, false)
            }
            Some(Note::NotSaved(file, problem)) => {
                let folder = file.parent().unwrap_or(file);
                let path = folder.display().to_string();
                let said = match problem {
                    WriteFailure::ReadOnly => Msg::ExportReadOnly { path },
                    WriteFailure::DiskFull => Msg::ExportDiskFull { path },
                    WriteFailure::Other => Msg::ExportNotWritten { path },
                };
                (said, true)
            }
            None if self.unread.is_some() => {
                let charset = self.unread.unwrap_or_default().to_owned();
                (Msg::AnswerNotDecoded { charset }, false)
            }
            None if self.view == View::Pretty && matches!(self.pretty, Pretty::NotPossible) => {
                (Msg::AnswerNotJson, false)
            }
            None if self.raw.len() > LARGE => (Msg::AnswerLarge, false),
            None => return None,
        };
        Some((said.0.text(cx), said.1))
    }

    pub(super) fn toolbar<H: HoldsBody>(&self, got: &Got, cx: &mut Context<H>) -> AnyElement {
        let is_text = self.is_text;
        let has_code = is_text && self.view != View::Preview && !self.is_formatting();
        let views = (is_text || self.picture.is_some()).then(|| self.views(got, cx));
        let languages = (is_text && self.view != View::Preview).then(|| self.languages(got, cx));
        let wrap = has_code.then(|| self.wrap_switch(got, cx));
        let mut buttons = Vec::new();
        if has_code {
            let (screen, got_here) = (cx.entity(), got.clone());
            let find = IconButton::new("answer-find", Icon::Search, Msg::AnswerFind.text(cx))
                .on_click(move |_, window, cx| {
                    screen.update(cx, |screen, cx| {
                        screen.with_body(&got_here, cx, |body, cx| {
                            body.code.update(cx, |code, cx| code.open_find(window, cx));
                        });
                    });
                });
            buttons.push(find.into_any_element());
            let (screen, got_here) = (cx.entity(), got.clone());
            let copy = IconButton::new("answer-copy", Icon::Copy, Msg::AnswerCopy.text(cx))
                .on_click(move |_, _, cx| {
                    screen.update(cx, |screen, cx| {
                        screen.with_body(&got_here, cx, |body, cx| body.copy(cx));
                    });
                });
            buttons.push(copy.into_any_element());
        }
        if H::SAVES {
            let (screen, got_here) = (cx.entity(), got.clone());
            let save = IconButton::new("answer-save", Icon::Download, Msg::AnswerSave.text(cx))
                .on_click(move |_, window, cx| {
                    screen.update(cx, |screen, cx| screen.save_body(&got_here, window, cx));
                });
            buttons.push(save.into_any_element());
        }
        let tools = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .ml_auto()
            .children(wrap)
            .children(buttons);
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(6.))
            .children(views)
            .children(languages)
            .child(tools)
            .into_any_element()
    }

    pub(super) fn note<H: HoldsBody>(&self, cx: &mut Context<H>) -> Option<AnyElement> {
        let (said, is_bad) = self.said(cx)?;
        let tokens = tokens(cx);
        let note = div()
            .id("answer-note")
            .test_support()
            .role(Role::Status)
            .named(said.clone())
            .flex_none()
            .px(px(16.))
            .py(px(6.))
            .border_t_1()
            .border_color(tokens.line)
            .text_color(if is_bad { tokens.red } else { tokens.muted })
            .child(words(said));
        Some(note.into_any_element())
    }
}
