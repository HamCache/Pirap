use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px};
use pirap_application::session::KeptOfTheBody;
use pirap_components::{Button, ButtonKind, Tone, banner, chip, problem, words};
use pirap_domain::request::RequestSettings;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::{Page, RequestChange, RequestCommand, RequestNotice, SavedAs};
use crate::screens::environment::model::BrokenFile;
use crate::shared::variables::EditsVariables as _;

impl RequestScreen {
    pub(super) fn does(
        &self,
        id: &'static str,
        label: Msg,
        command: RequestCommand,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id, label.text(cx)).on_click(cx.listener(move |screen, _, _, cx| {
            screen.send(command.clone(), cx);
        }))
    }

    pub fn save_now(&self, cx: &mut Context<Self>) {
        let typed = self.typed_and_not_left(cx);
        let page = self.model.page.as_ref();
        let to_save = page.filter(|page| {
            page.broken.is_none()
                && (page.item.path.is_unsaved()
                    || page.item.draft.is_some()
                    || typed.is_some()
                    || self.has_typed_text(cx))
        });
        if let Some(page) = to_save {
            if let Some((place, change)) = typed {
                self.send(RequestCommand::Edit { place, change }, cx);
            }
            self.send(RequestCommand::Save(page.item.path.clone()), cx);
        }
    }

    pub(super) fn header(&self, page: &Page, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let path = &page.item.path;
        let is_unsaved = path.is_unsaved();
        let edits = page.item.draft.as_ref().map(|draft| draft.changes);
        let has_draft = edits.is_some();
        let state = match edits {
            Some(_) if is_unsaved => Some(Msg::RequestDraftNew),
            Some(edits) => Some(Msg::RequestDraft {
                count: digits(edits as u64),
            }),
            None => None,
        };
        let groups = page.groups.join(" / ");
        let actions = if is_unsaved {
            vec![
                self.does(
                    "discard-request",
                    Msg::RequestDiscard,
                    RequestCommand::AskToDiscard(path.clone()),
                    cx,
                ),
                self.does(
                    "save-request",
                    Msg::RequestSaveTo,
                    RequestCommand::Save(path.clone()),
                    cx,
                )
                .kind(ButtonKind::Save),
            ]
        } else {
            vec![
                self.does(
                    "view-changes",
                    Msg::RequestViewChanges,
                    RequestCommand::ShowChanges(path.clone()),
                    cx,
                )
                .disabled(!has_draft),
                self.does(
                    "restore-request",
                    Msg::RequestRestore,
                    RequestCommand::AskToDiscard(path.clone()),
                    cx,
                )
                .disabled(!has_draft),
                self.does(
                    "save-request",
                    Msg::CommonSave,
                    RequestCommand::Save(path.clone()),
                    cx,
                )
                .kind(if has_draft {
                    ButtonKind::Save
                } else {
                    ButtonKind::Plain
                })
                .disabled(!has_draft),
            ]
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .pt(px(12.))
            .pb(px(8.))
            .child(
                words(self.name(&page.item.name, cx))
                    .min_w_0()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .truncate(),
            )
            .children((!groups.is_empty()).then(|| {
                words(groups)
                    .min_w_0()
                    .flex_shrink(3.)
                    .text_color(tokens.muted)
                    .truncate()
            }))
            .children(state.map(|state| chip(state.text(cx), cx)))
            .child(div().flex_1())
            .children(actions)
            .into_any_element()
    }

    pub(super) fn notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.model.page.as_ref()?;
        let path = page.item.path.clone();
        let name = self.name(&page.item.name, cx).to_string();
        let file = format!("{}.yaml", path.file_stem());
        let use_draft = RequestCommand::UseDraft(path.clone());
        let use_file = RequestCommand::UseFile(path.clone());
        let (tone, message, actions) = match self.model.notice.as_ref()? {
            RequestNotice::ChangedOutside => (
                Tone::Notice,
                Msg::RequestChangedOutside { name },
                vec![
                    self.does(
                        "compare-changes",
                        Msg::RequestViewChanges,
                        RequestCommand::ShowChanges(path),
                        cx,
                    ),
                    self.does("use-file", Msg::RequestUseFile, use_file, cx),
                    self.does("use-draft", Msg::RequestUseDraft, use_draft, cx),
                ],
            ),
            RequestNotice::DeletedOutside => (
                Tone::Notice,
                Msg::RequestDeletedOutside { name },
                vec![
                    self.does("use-file", Msg::RequestDropDraft, use_file, cx),
                    self.does("use-draft", Msg::RequestUseDraft, use_draft, cx),
                ],
            ),
            RequestNotice::BrokenOutside => {
                (Tone::Notice, Msg::RequestBrokenDraft { file }, Vec::new())
            }
            RequestNotice::Reopened(body) => {
                let message = match body {
                    KeptOfTheBody::Whole => Msg::RequestReopened,
                    KeptOfTheBody::FirstPart => Msg::RequestReopenedCut,
                    KeptOfTheBody::Nothing => Msg::RequestReopenedNoBody,
                };
                let close = RequestCommand::CloseReopenedLine(path);
                let got_it = self.does("reopened-got-it", Msg::RequestReopenedGotIt, close, cx);
                (Tone::Notice, message, vec![got_it])
            }
            RequestNotice::ToFix(to_fix) => {
                let message = self.not_saved_message(to_fix, cx);
                let to_fix = to_fix.clone();
                let next = Button::new("next-place", Msg::RequestNextPlace.text(cx)).on_click(
                    cx.listener(move |screen, _, window, cx| {
                        screen.next_place(&to_fix, window, cx);
                    }),
                );
                (Tone::Notice, message, vec![next])
            }
            RequestNotice::Saved(saved) => {
                let message = match saved {
                    SavedAs::Plainly => Msg::RequestSaved,
                    SavedAs::NotSecret => Msg::EnvironmentSavedNotSecret,
                    SavedAs::AsTyped => Msg::RequestSavedAsIs,
                    SavedAs::Moved { count, group } => Msg::RequestSavedMoved {
                        count: digits(*count as u64),
                        group: group.to_string(),
                    },
                };
                (Tone::Done, message, Vec::new())
            }
        };
        let actions = actions.into_iter().map(IntoElement::into_any_element);
        let notice = banner("request-notice", tone, &message, actions.collect(), cx);
        Some(notice.into_any_element())
    }

    pub(super) fn skips_tls(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.model.page.as_ref()?;
        if page.request.settings.verify_tls {
            return None;
        }
        let settings = RequestSettings {
            verify_tls: true,
            ..page.request.settings.clone()
        };
        let place = page.place.clone();
        let turn_on = Button::new("turn-tls-on", Msg::RequestTlsOn.text(cx)).on_click(cx.listener(
            move |screen, _, _, cx| {
                if let Some(place) = place.clone() {
                    let change = RequestChange::Settings(Box::new(settings.clone()));
                    screen.send(RequestCommand::Edit { place, change }, cx);
                }
            },
        ));
        let actions = vec![turn_on.into_any_element()];
        let notice = banner("tls-off", Tone::Notice, &Msg::RequestTlsOff, actions, cx);
        Some(notice.into_any_element())
    }

    pub(super) fn broken(&self, page: &Page, broken: BrokenFile, cx: &gpui_kit::App) -> AnyElement {
        let file = format!("{}.yaml", page.item.path.file_stem());
        let title = match broken {
            BrokenFile::Invalid { line: Some(line) } => Msg::EnvironmentBrokenLine {
                file,
                line: line.to_string(),
            },
            _ => Msg::RequestBroken { file },
        };
        let about = match broken {
            BrokenFile::Invalid { .. } | BrokenFile::Unreadable => Msg::RequestBrokenAbout,
            BrokenFile::NewerFormat(format) => Msg::EnvironmentBrokenNewer {
                format: format.get().to_string(),
            },
            BrokenFile::NoPermission => Msg::EnvironmentBrokenAccess,
            BrokenFile::Link => Msg::EnvironmentBrokenLink,
        };
        let about = words(about.text(cx));
        problem("request-problem", title.text(cx), about, Vec::new(), cx)
            .m(px(16.))
            .into_any_element()
    }
}
