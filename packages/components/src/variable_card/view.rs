use gpui_kit::base::{FocusTrapElement as _, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, BoxShadow, ClipboardItem, Context, Div, FontWeight,
    KeyDownEvent, Role, SharedString, Window, black, canvas, deferred, div, px, size,
};
use pirap_domain::{DocKind, DocPath, Level, ValueSource};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::{LINE_HEIGHT, TEXT_SIZE, code_font, text_font, tokens};

use super::data::{
    CardAnswer, CardContent, CardEvent, CardInUse, CardQuestion, CardSide, CardSlot, CardStanding,
    CardValue, NoCollection, SIDES,
};
use super::field::{SlotField, Typed};
use super::place::{GAP, Over, Place};
use super::{Note, Opened, Step, VariableCard};
use crate::utilities::words::rich_in;
use crate::{Button, Check, Field, IconButton, Named as _, Press, TextArea, spoken, words};

const CARD_LAYER: usize = 2;
const LONGEST_SHOWN: usize = 160;
const SMALL: f32 = 12.;

fn shortened(value: &str) -> String {
    let line = value.lines().next().unwrap_or_default();
    let mut letters = line.chars();
    let mut short: String = letters.by_ref().take(LONGEST_SHOWN).collect();
    if letters.next().is_some() || line.len() < value.len() {
        short.push('…');
    }
    short
}

fn has_a_page(document: &DocPath) -> bool {
    matches!(
        document.kind(),
        DocKind::Environment | DocKind::Globals | DocKind::Collection | DocKind::Folder
    )
}

fn side_name(side: CardSide) -> &'static str {
    match side {
        CardSide::Collection => "collection",
        CardSide::Environment => "environment",
    }
}

fn mark(icon: Icon, text: Msg, ink: gpui_kit::Rgba, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
        .child(icon.sized(14.).text_color(ink))
        .child(words(text.text(cx)))
}

fn standing(slot: &CardSlot, cx: &App) -> Option<(Msg, AnyElement)> {
    let tokens = tokens(cx);
    let quiet = |text: Msg| {
        let shown = words(text.text(cx)).text_color(tokens.muted);
        (text, shown.into_any_element())
    };
    match slot.standing {
        CardStanding::Empty => None,
        CardStanding::Overridden => Some(quiet(Msg::CardOverridden)),
        CardStanding::SwitchedOff => Some(quiet(Msg::CardSwitchedOff)),
        CardStanding::InUse => {
            let shown = mark(Icon::Check, Msg::CardInUse, tokens.accent, cx);
            Some((Msg::CardInUse, shown.into_any_element()))
        }
    }
}

fn where_from(in_use: &CardInUse, content: &CardContent) -> Msg {
    let holder = in_use.holder.as_ref();
    let title = holder.map(|holder| holder.title.to_string());
    let title = title.unwrap_or_default();
    match (in_use.source, in_use.level) {
        (ValueSource::LocalFile, _) if content.collection.is_err() => Msg::CardFromScriptAlone,
        (ValueSource::LocalFile, _) => Msg::CardFromScript,
        (_, Level::Run) => Msg::CardFromRun,
        (_, Level::Flow) => Msg::CardFromFlow,
        (_, Level::Folder { .. }) => Msg::CardFromFolder { title },
        (_, Level::Collection) => Msg::CardFromCollection { title },
        (_, Level::Environment) => Msg::CardFromEnvironment { title },
        (_, Level::Global) => Msg::CardFromGlobal,
    }
}

fn boxed(title: &Msg, about: Msg, button: Option<Button>, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(11.))
        .py(px(9.))
        .mb(px(8.))
        .rounded(px(9.))
        .bg(tokens(cx).tint)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(rich_in(title, Default::default(), cx))
                .child(words(about.text(cx))),
        )
        .children(button)
}

impl Note {
    fn said(&self, content: &CardContent, cx: &App) -> Option<SharedString> {
        let said = match self {
            Self::Saved(sides) => match sides.as_slice() {
                [side] => Msg::CardSaved {
                    place: content.place(*side, cx).to_string(),
                },
                _ => Msg::CardSavedBoth,
            },
            Self::Undone => Msg::CardUndone,
            Self::Copied => Msg::CommonCopied,
            Self::CopyFailed => Msg::CommonCopyFailed,
            Self::None | Self::Failed(_) | Self::ChangedElsewhere(_) | Self::CouldNotUndo(_) => {
                return None;
            }
        };
        Some(said.text(cx))
    }
}

struct Drawn<'a> {
    opened: &'a Opened,
    content: &'a CardContent,
    is_changed: bool,
}

impl VariableCard {
    fn header(&self, drawn: &Drawn<'_>, cx: &App) -> Div {
        let tokens = tokens(cx);
        let content = drawn.content;
        let sign = if content.is_shown_as_secret() {
            Some(mark(Icon::Lock, Msg::CardSecret, tokens.violet, cx))
        } else if content.in_use.is_none() {
            Some(mark(Icon::Warning, Msg::VariableMissing, tokens.red, cx))
        } else {
            None
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .mb(px(8.))
            .child(
                words(content.name.to_string())
                    .font(code_font())
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .min_w_0()
                    .truncate(),
            )
            .children(sign)
    }

    fn used_from_elsewhere(&self, drawn: &Drawn<'_>, cx: &mut Context<Self>) -> Option<Div> {
        let in_use = drawn.content.used_from_elsewhere()?;
        let title = match &in_use.value {
            CardValue::Plain(value) => Msg::CardUsedValue {
                value: shortened(value),
            },
            CardValue::Secret { .. } => Msg::CardUsedSecret,
        };
        let is_from_a_script = in_use.source == ValueSource::LocalFile;
        let button = if is_from_a_script {
            Some((Msg::CardClear, CardEvent::ClearAsked))
        } else {
            let page = in_use.holder.as_ref();
            page.filter(|holder| has_a_page(&holder.document))
                .map(|holder| {
                    let event = CardEvent::OpenAsked(holder.document.clone());
                    (Msg::CardOpenPage, event)
                })
        };
        let button = button.map(|(label, event)| {
            let is_disabled = drawn.is_changed && !is_from_a_script;
            self.asks("variable-card-elsewhere", label, event, is_disabled, cx)
        });
        let about = where_from(in_use, drawn.content);
        Some(boxed(&title, about, button, cx))
    }

    fn asks(
        &self,
        id: &'static str,
        label: Msg,
        event: CardEvent,
        is_disabled: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id, label.text(cx))
            .disabled(is_disabled)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
    }

    fn drafts(&self, drawn: &Drawn<'_>, cx: &mut Context<Self>) -> Vec<Div> {
        let is_alone = drawn.content.collection.is_err();
        let slots = drawn.content.slots();
        slots
            .filter(|(_, slot)| slot.is_in_a_draft)
            .map(|(side, slot)| {
                let title = Msg::CardDraftTitle {
                    title: slot.holder.title.to_string(),
                };
                let (id, about) = match side {
                    CardSide::Collection => ("variable-card-draft-above", Msg::CardDraftAbove),
                    CardSide::Environment if is_alone => {
                        ("variable-card-draft-below", Msg::CardDraftOnly)
                    }
                    CardSide::Environment => ("variable-card-draft-below", Msg::CardDraftBelow),
                };
                let document = &slot.holder.document;
                let button = has_a_page(document).then(|| {
                    let event = CardEvent::OpenAsked(document.clone());
                    self.asks(id, Msg::CardOpenDraft, event, drawn.is_changed, cx)
                });
                boxed(&title, about, button, cx)
            })
            .collect()
    }

    fn slot(&self, side: CardSide, drawn: &Drawn<'_>, cx: &mut Context<Self>) -> Option<Div> {
        let tokens = tokens(cx);
        let slot = drawn.content.slot(side)?;
        let field = drawn.opened.field(side)?;
        let is_stranded = drawn.opened.is_stranded(side, cx);
        let holder = if is_stranded {
            &field.holder
        } else {
            &slot.holder
        };
        let (label, title) = match side {
            CardSide::Collection => (Msg::CardVars, holder.title.clone()),
            CardSide::Environment if holder.is_global() => {
                (Msg::CardGlobal, Msg::CardNoEnvironment.text(cx))
            }
            CardSide::Environment => (Msg::CardEnvironment, holder.title.clone()),
        };
        let label = label.text(cx);
        let standing = standing(slot, cx).filter(|_| !is_stranded);
        let mut said = format!("{label} {title}");
        if let Some((standing, _)) = &standing {
            said = format!("{said}, {}", standing.text(cx));
        }
        if field.is_hidden(cx) || matches!(field.typed, Typed::Covered { .. }) {
            said = Msg::CardHiddenLabel { label: said }.text(cx).to_string();
        }
        let names = div()
            .flex()
            .items_baseline()
            .gap(px(7.))
            .flex_1()
            .min_w_0()
            .child(words(label).flex_none().font_weight(FontWeight::SEMIBOLD))
            .child(
                words(title)
                    .text_size(px(SMALL))
                    .text_color(tokens.muted)
                    .min_w_0()
                    .truncate(),
            );
        let line = div()
            .flex()
            .justify_between()
            .items_center()
            .gap(px(10.))
            .mb(px(3.))
            .child(names)
            .children(standing.map(|(_, shown)| shown));
        let problem = slot.problem.clone().filter(|_| !is_stranded);
        let problem = problem.map(|problem| {
            words(problem)
                .mt(px(3.))
                .text_size(px(SMALL))
                .text_color(tokens.red)
        });
        Some(
            div()
                .flex_none()
                .my(px(4.))
                .child(line)
                .child(self.field(side, field, said.into(), drawn, cx))
                .children(problem),
        )
    }

    fn field(
        &self,
        side: CardSide,
        field: &SlotField,
        label: SharedString,
        drawn: &Drawn<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = side_name(side);
        let is_wrong = match &drawn.opened.step {
            Step::Asking { side: asked, .. } => *asked == side,
            Step::Typing(Note::ChangedElsewhere(changed)) => changed.contains(&side),
            Step::Typing(_) | Step::Saving(_) => false,
        };
        let is_fixed =
            !drawn.opened.can_be_typed_in(side, cx) || matches!(drawn.opened.step, Step::Saving(_));
        let id = format!("variable-card-{name}");
        let input = match &field.typed {
            Typed::Line(line) => {
                let is_empty = line.read(cx).text().len() == 0;
                let card = cx.weak_entity();
                Field::new(id, label, line)
                    .when(!is_empty, Field::code)
                    .wrong(is_wrong)
                    .read_only(is_fixed)
                    .min_h(px(36.))
                    .on_paste(move |clip, window, cx| {
                        let Some(text) = clip.text() else {
                            return false;
                        };
                        card.update(cx, |card, cx| card.paste(side, &text, window, cx))
                            .unwrap_or_default()
                    })
                    .into_any_element()
            }
            Typed::Covered { cover, .. } => Field::new(id, label, cover)
                .wrong(is_wrong)
                .read_only(true)
                .min_h(px(36.))
                .into_any_element(),
            Typed::Lines(lines) => TextArea::new(id, label, lines)
                .code()
                .wrong(is_wrong)
                .disabled(is_fixed)
                .into_any_element(),
        };
        let place = drawn.content.place(side, cx).to_string();
        let eye = field.has_an_eye(cx).then(|| {
            let (icon, label) = if field.is_masked() {
                (
                    Icon::Eye,
                    Msg::CardShow {
                        place: place.clone(),
                    },
                )
            } else {
                (
                    Icon::EyeOff,
                    Msg::CardHide {
                        place: place.clone(),
                    },
                )
            };
            IconButton::new(("variable-card-eye", side as usize), icon, label.text(cx))
                .on(!field.is_masked())
                .on_click(cx.listener(move |card, _, window, cx| {
                    card.turn_the_eye(side, window, cx);
                }))
        });
        let copy = field.can_be_copied(cx).then(|| {
            let label = Msg::CardCopy { place }.text(cx);
            IconButton::new(("variable-card-copy", side as usize), Icon::Copy, label)
                .on_click(cx.listener(move |card, _, _, cx| card.copy(side, cx)))
        });
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(div().flex_1().min_w_0().child(input))
            .children(eye)
            .children(copy)
    }

    fn copy(&mut self, side: CardSide, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.opened else {
            return;
        };
        let field = opened.field(side);
        let Some(text) = field.and_then(|field| field.plain_text(cx)) else {
            cx.emit(CardEvent::CopyAsked(side));
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        if let Step::Typing(note) = &mut opened.step
            && !matches!(note, Note::ChangedElsewhere(_))
        {
            *note = Note::Copied;
        }
        cx.notify();
    }

    fn paste(
        &mut self,
        side: CardSide,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let field = self
            .opened
            .as_mut()
            .and_then(|opened| opened.field_mut(side));
        let is_taken = field.is_some_and(|field| field.paste(text, window, cx));
        if is_taken {
            self.heard_typing(cx);
        }
        is_taken
    }

    fn notes(&self, drawn: &Drawn<'_>, cx: &App) -> Vec<AnyElement> {
        let quiet = |text: Msg| {
            words(text.text(cx))
                .flex_none()
                .mt(px(6.))
                .text_color(tokens(cx).muted)
                .into_any_element()
        };
        let mut notes = Vec::new();
        match drawn.content.collection {
            Err(NoCollection::HeaderSet) => notes.push(quiet(Msg::CardOnlyHeaders)),
            Err(NoCollection::LostRequest) => notes.push(quiet(Msg::CardOnlyStep)),
            Ok(_) => {}
        }
        let is_asking = matches!(drawn.opened.step, Step::Asking { .. });
        if drawn.content.adds_a_secret() && !is_asking {
            notes.push(quiet(Msg::CardAddedIsSecret));
        }
        notes
    }

    fn alarm(&self, drawn: &Drawn<'_>, cx: &App) -> Option<SharedString> {
        let content = drawn.content;
        let file = |side: CardSide| content.slot(side).map(CardSlot::file).unwrap_or_default();
        let stranded = drawn.opened.stranded_side(cx).and_then(|side| {
            let typed_for = &drawn.opened.field(side)?.holder;
            Some(Msg::CardTypedElsewhere {
                typed_for: typed_for.place(side, cx).to_string(),
                now: content.place(side, cx).to_string(),
            })
        });
        if let (Some(message), Step::Typing(_)) = (stranded, &drawn.opened.step) {
            return Some(message.text(cx));
        }
        let message = match &drawn.opened.step {
            Step::Asking { side, question, .. } => match question {
                CardQuestion::LooksSecret { copy_of: None } => {
                    Msg::CardLooksSecret { file: file(*side) }
                }
                CardQuestion::LooksSecret {
                    copy_of: Some(secret),
                } => Msg::CardCopiesSecret {
                    variable: secret.variable.to_string(),
                    elsewhere: secret.title.to_string(),
                    file: file(*side),
                },
                CardQuestion::SecretElsewhere { title } => {
                    let here = content
                        .slot(*side)
                        .map(|slot| slot.holder.title.to_string());
                    Msg::CardSecretElsewhere {
                        name: content.name.to_string(),
                        elsewhere: title.to_string(),
                        here: here.unwrap_or_default(),
                        file: file(*side),
                    }
                }
            },
            Step::Typing(Note::Failed(reason)) => Msg::CardFailed {
                reason: reason.to_string(),
            },
            Step::Typing(Note::CouldNotUndo(side)) => Msg::CardCannotUndo { file: file(*side) },
            Step::Typing(Note::ChangedElsewhere(sides)) => {
                let told = sides.iter().map(|side| {
                    let now = content.slot(*side).and_then(|slot| slot.value.as_ref());
                    let message = match now {
                        Some(CardValue::Plain(now)) => Msg::CardChangedElsewhereTo {
                            file: file(*side),
                            value: shortened(now),
                        },
                        Some(CardValue::Secret { .. }) | None => {
                            Msg::CardChangedElsewhere { file: file(*side) }
                        }
                    };
                    message.text(cx)
                });
                let told: Vec<SharedString> = told.collect();
                return Some(told.join("\n").into());
            }
            Step::Typing(_) | Step::Saving(_) => return None,
        };
        Some(message.text(cx))
    }

    fn footer(&self, drawn: &Drawn<'_>, cx: &mut Context<Self>) -> Div {
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .mt(px(10.))
            .min_h(px(32.));
        let cancel = Button::new("variable-card-cancel", Msg::CommonCancel.text(cx))
            .on_click(cx.listener(|card, _, window, cx| card.cancel(window, cx)));
        let small = |text: SharedString| {
            words(text)
                .flex_1()
                .min_w_0()
                .text_size(px(SMALL))
                .text_color(tokens(cx).muted)
        };
        let save = Button::new("variable-card-save", Msg::CommonSave.text(cx)).primary();
        let note = match &drawn.opened.step {
            Step::Asking {
                is_not_a_secret, ..
            } => {
                let as_it_is = if *is_not_a_secret {
                    CardAnswer::NotASecret
                } else {
                    CardAnswer::SaveAsItIs
                };
                let answers = |answer: CardAnswer| {
                    cx.listener(move |card: &mut Self, _: &_, window: &mut Window, cx| {
                        card.answer(answer, window, cx);
                    })
                };
                let keep = Button::new("variable-card-as-is", Msg::CardSaveAsIs.text(cx))
                    .on_click(answers(as_it_is));
                let label = Button::new("variable-card-secret", Msg::CardLabelSecret.text(cx))
                    .primary()
                    .on_click(answers(CardAnswer::KeepSecret));
                return foot
                    .child(cancel)
                    .child(div().flex_1())
                    .child(keep)
                    .child(label);
            }
            Step::Saving(_) => {
                return foot
                    .child(small(Msg::CardSaving.text(cx)))
                    .child(cancel.disabled(true))
                    .child(save.working(true));
            }
            Step::Typing(note) => note,
        };
        if drawn.is_changed {
            let is_saveable = drawn.opened.saveable_sides(cx).next().is_some();
            let save = save
                .disabled(!is_saveable)
                .on_click(cx.listener(|card, _, _, cx| card.save(cx)));
            let keys = small(Msg::CardKeys.text(cx));
            return foot.child(keys).child(cancel).child(save);
        }
        let Some(said) = note.said(drawn.content, cx) else {
            return foot.child(small(Msg::CardKeys.text(cx)));
        };
        let is_done = matches!(note, Note::Saved(_));
        let green = tokens(cx).green;
        foot.children(is_done.then(|| Icon::Check.sized(14.).text_color(green)))
            .child(words(said).flex_1().min_w_0().text_size(px(SMALL)))
            .children(is_done.then(|| self.undo_link(cx)))
    }

    fn undo_link(&self, cx: &mut Context<Self>) -> Press {
        let label = Msg::CardUndo.text(cx);
        Press::new("variable-card-undo", label.clone())
            .radius(4.)
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tokens(cx).accent)
            .on_click(cx.listener(|card, _, window, cx| card.undo(window, cx)))
            .child(words(label))
    }

    fn not_a_secret(&self, drawn: &Drawn<'_>, cx: &mut Context<Self>) -> Option<Check> {
        let Step::Asking {
            question: CardQuestion::LooksSecret { .. },
            is_not_a_secret,
            ..
        } = &drawn.opened.step
        else {
            return None;
        };
        let label = Msg::CardNotSecret.text(cx);
        let card = cx.weak_entity();
        let check = Check::new(
            "variable-card-not-secret",
            label.clone(),
            *is_not_a_secret,
            move |is_on, _, cx| {
                let _ = card.update(cx, |card, cx| card.say_it_is_not_a_secret(is_on, cx));
            },
        );
        Some(check.text(label))
    }

    fn say_it_is_not_a_secret(&mut self, is_on: bool, cx: &mut Context<Self>) {
        if let Some(Opened {
            step: Step::Asking {
                is_not_a_secret, ..
            },
            ..
        }) = &mut self.opened
        {
            *is_not_a_secret = is_on;
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(window, cx),
            "enter" if self.is_on_a_cover(window, cx) => self.save_or_close(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn is_on_a_cover(&self, window: &Window, cx: &App) -> bool {
        self.opened.as_ref().is_some_and(|opened| {
            SIDES.into_iter().any(|side| {
                opened.field(side).is_some_and(|field| {
                    matches!(field.typed, Typed::Covered { .. })
                        && field.typed.is_focused(window, cx)
                })
            })
        })
    }

    fn card(&mut self, place: Place, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tokens = tokens(cx);
        let opened = self.opened.as_ref()?;
        let content = opened.content.as_ref()?;
        let drawn = Drawn {
            opened,
            content,
            is_changed: opened.is_changed(cx),
        };
        let alarm = self.alarm(&drawn, cx).map(|alarm| {
            div()
                .id("variable-card-alarm")
                .test_support()
                .role(Role::Alert)
                .named(alarm.clone())
                .flex()
                .flex_none()
                .gap(px(7.))
                .mt(px(8.))
                .text_color(tokens.red)
                .child(Icon::Warning.sized(16.).mt(px(2.)).text_color(tokens.red))
                .child(words(alarm).flex_1().min_w_0())
        });
        let said = match &opened.step {
            Step::Typing(note) => note.said(content, cx).unwrap_or_default(),
            Step::Saving(_) => Msg::CardSaving.text(cx),
            Step::Asking { .. } => SharedString::default(),
        };
        let label = Msg::CardLabel {
            name: content.name.to_string(),
        };
        let shadow = BoxShadow::new(px(0.), px(16.), black().opacity(0.3)).blur_radius(px(40.));
        let slots = SIDES.map(|side| self.slot(side, &drawn, cx));
        let frame = div()
            .id("variable-card")
            .test_support()
            .role(Role::Dialog)
            .named(label.text(cx))
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(place.width)
            .max_h(place.tallest)
            .overflow_y_scroll()
            .px(px(14.))
            .py(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.popover)
            .shadow(vec![shadow])
            .font(text_font())
            .text_size(px(TEXT_SIZE))
            .line_height(gpui_kit::relative(LINE_HEIGHT))
            .text_color(tokens.ink)
            .child(self.header(&drawn, cx))
            .children(self.used_from_elsewhere(&drawn, cx))
            .children(self.drafts(&drawn, cx))
            .children(slots.into_iter().flatten())
            .children(self.notes(&drawn, cx))
            .children(alarm)
            .children(
                self.not_a_secret(&drawn, cx)
                    .map(|check| div().flex().mt(px(4.)).child(check)),
            )
            .child(self.footer(&drawn, cx))
            .child(spoken("variable-card-said", said))
            .focus_trap("variable-card", &self.frame);
        let bridge = || div().h(px(GAP)).flex_none();
        let whole = div()
            .id("variable-card-place")
            .occlude()
            .flex()
            .flex_col()
            .on_hover(cx.listener(|card, is_on, window, cx| {
                card.mouse_is_on_the_card(*is_on, window, cx);
            }))
            .on_mouse_down_out(cx.listener(|card, _, window, cx| card.leave(window, cx)));
        let whole = match place.over {
            Over::Below => whole.child(bridge()).child(frame),
            Over::Above => whole.child(frame).child(bridge()),
        };
        Some(whole.into_any_element())
    }

    fn placed(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Place, AnyElement)> {
        let opened = self.opened.as_mut()?;
        opened.spot.follow_the_text(cx);
        let place = Place::beside(opened.spot.place.bounds, window.viewport_size());
        Some((place, self.card(place, cx)?))
    }
}

impl Render for VariableCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reached = self.reached.as_ref().filter(|_| self.opened.is_none());
        let hint = reached.map(|(_, name)| {
            let name = name.to_string();
            Msg::CardOpenHint { name }.text(cx)
        });
        let card = cx.entity();
        let drawing = self.opened.is_some().then(|| {
            canvas(
                move |_, window, cx| {
                    let placed = card.update(cx, |card, cx| card.placed(window, cx));
                    let (place, mut drawn) = placed?;
                    let room = size(place.width.into(), AvailableSpace::MinContent);
                    let taken = drawn.layout_as_root(room, window, cx);
                    drawn.prepaint_at(place.origin(taken.height), window, cx);
                    Some(drawn)
                },
                |_, drawn, window, cx| {
                    if let Some(mut drawn) = drawn {
                        drawn.paint(window, cx);
                    }
                },
            )
            .absolute()
            .size_full()
        });
        div()
            .absolute()
            .size_0()
            .child(spoken("variable-card-hint", hint.unwrap_or_default()))
            .children(drawing.map(|drawing| deferred(drawing).with_priority(CARD_LAYER)))
    }
}
