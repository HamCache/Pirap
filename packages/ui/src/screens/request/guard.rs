use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, div, px};
use pirap_components::{
    Button, ButtonKind, Check, IconButton, Modal, ModalKind, code, rich, words,
};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::RequestScreen;
use super::model::{GuardAnswer, GuardedField, RequestCommand, RequestGuard, Spot};
use super::questions::Asking;

const HIDDEN: &str = "••••••••••••";

struct Row<'a> {
    index: usize,
    field: &'a GuardedField,
    is_kept: bool,
    is_open: bool,
    place: Option<usize>,
}

impl RequestScreen {
    fn guarded_values(&self, row: &Row<'_>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tokens = tokens(cx);
        let (index, is_open) = (row.index, row.is_open);
        let name = row.field.name.text(cx).to_string();
        let (icon, label) = if is_open {
            (Icon::EyeOff, Msg::EnvironmentHide { name })
        } else {
            (Icon::Eye, Msg::EnvironmentShow { name })
        };
        let values = row.field.values.iter().enumerate();
        values
            .map(|(at, value)| {
                let shown = if is_open {
                    value.secret.expose().to_owned()
                } else {
                    HIDDEN.to_owned()
                };
                let eye = (at == 0).then(|| {
                    IconButton::new(("reveal-guarded", index), icon, label.text(cx))
                        .on(is_open)
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            if let Some(asking) = &mut screen.asking
                                && !asking.revealed.remove(&index)
                            {
                                asking.revealed.insert(index);
                            }
                            cx.notify();
                        }))
                });
                let becomes = value.becomes.clone().filter(|_| !row.is_kept);
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_h(px(26.))
                    .child(code(shown).min_w_0().truncate())
                    .children(eye)
                    .children(becomes.map(|becomes| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .child(Icon::Arrow.sized(14.).text_color(tokens.muted))
                            .child(
                                code(becomes)
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.accent),
                            )
                    }))
                    .into_any_element()
            })
            .collect()
    }

    fn guarded_lines(&self, row: &Row<'_>) -> Vec<AnyElement> {
        let lines = &row.field.lines;
        lines
            .iter()
            .map(|(number, line)| {
                let shown = if lines.len() > 1 {
                    format!("{}  {line}", digits(*number as u64))
                } else {
                    line.to_string()
                };
                code(shown).min_w_0().into_any_element()
            })
            .collect()
    }

    fn go_to(
        &self,
        row: &Row<'_>,
        guard: &RequestGuard,
        not_secret: Vec<usize>,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let at = row.place?;
        let label = match row.field.spot? {
            Spot::Script { line, .. } => Msg::RequestGuardGotoLine {
                line: digits(u64::from(line)),
            },
            Spot::Docs { line } => Msg::RequestGuardGotoLine {
                line: digits(line as u64),
            },
            Spot::HeaderNote { row } | Spot::ParamNote { row } | Spot::BodyNote { row } => {
                Msg::RequestGuardGotoRow {
                    row: digits(row as u64 + 1),
                }
            }
        };
        let command = RequestCommand::AnswerGuard {
            path: guard.path.clone(),
            answer: GuardAnswer::Show { not_secret, at },
        };
        let go = Button::new(("go-to", row.index), label.text(cx));
        Some(go.on_click(cx.listener(move |screen, _, _, cx| {
            screen.send(command.clone(), cx);
        })))
    }

    fn guarded(
        &self,
        row: Row<'_>,
        go: Option<Button>,
        is_first: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let index = row.index;
        let name = row.field.name.text(cx).to_string();
        let shown = if row.is_kept && !row.field.can_be_moved {
            vec![
                words(Msg::RequestGuardKept.text(cx))
                    .text_color(tokens.muted)
                    .into_any_element(),
            ]
        } else if row.field.can_be_moved {
            let mut shown = self.guarded_values(&row, cx);
            if row.is_kept {
                let note = words(Msg::RequestGuardKept.text(cx)).text_color(tokens.muted);
                shown.push(note.into_any_element());
            }
            shown
        } else {
            self.guarded_lines(&row)
        };
        let screen = cx.entity();
        let heading = div()
            .flex()
            .items_baseline()
            .gap(px(8.))
            .child(words(row.field.kind.text(cx)).text_color(tokens.muted))
            .child(
                words(name.clone())
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD),
            );
        div()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(14.))
            .py(px(11.))
            .when(!is_first, |row| row.border_t_1().border_color(tokens.line))
            .child(div().flex_1().min_w_0().child(heading).children(shown))
            .children(go)
            .child(
                Check::new(
                    ("not-secret", index),
                    Msg::GuardNotSecretName { name }.text(cx),
                    row.is_kept,
                    move |is_on, _, cx| {
                        screen.update(cx, |screen, cx| {
                            if let Some(asking) = &mut screen.asking {
                                if is_on {
                                    asking.not_secret.insert(index);
                                } else {
                                    asking.not_secret.remove(&index);
                                }
                            }
                            cx.notify();
                        });
                    },
                )
                .text(Msg::GuardNotSecret.text(cx)),
            )
            .into_any_element()
    }

    fn guarded_rows(
        &self,
        guard: &RequestGuard,
        asking: &Asking,
        movable: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let tokens = tokens(cx);
        let is_kept = |index: &usize| asking.not_secret.contains(index);
        let not_secret: Vec<usize> = (0..guard.values.len()).filter(is_kept).collect();
        let mut place = 0;
        let mut rows = Vec::new();
        for (index, field) in guard.values.iter().enumerate() {
            if field.can_be_moved != movable {
                continue;
            }
            let is_left = !movable && !is_kept(&index);
            let row = Row {
                index,
                field,
                is_kept: is_kept(&index),
                is_open: asking.revealed.contains(&index),
                place: is_left.then_some(place),
            };
            place += usize::from(is_left);
            let go = self.go_to(&row, guard, not_secret.clone(), cx);
            rows.push(self.guarded(row, go, rows.is_empty(), cx));
        }
        (!rows.is_empty()).then(|| {
            div()
                .flex_none()
                .rounded(px(10.))
                .border_1()
                .border_color(tokens.line)
                .bg(tokens.sunk)
                .children(rows)
        })
    }

    pub(super) fn guard(
        &self,
        guard: &RequestGuard,
        asking: &Asking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let count = guard.values.len();
        let not_secret: Vec<usize> = (0..count)
            .filter(|index| asking.not_secret.contains(index))
            .collect();
        let left = |movable: bool| {
            let values = guard.values.iter().enumerate();
            values
                .filter(|(index, field)| {
                    field.can_be_moved == movable && !not_secret.contains(index)
                })
                .count()
        };
        let (movable, stuck) = (left(true), left(false));
        let has_stuck = guard.values.iter().any(|field| !field.can_be_moved);
        let answer = |answer| RequestCommand::AnswerGuard {
            path: guard.path.clone(),
            answer,
        };
        let as_it_is = answer(GuardAnswer::SaveAsItIs);
        let decided = answer(if stuck > 0 {
            GuardAnswer::Fix {
                not_secret: not_secret.clone(),
            }
        } else {
            GuardAnswer::Move {
                not_secret: not_secret.clone(),
            }
        });
        let number = |count: usize| digits(count as u64);
        let go = match (movable, stuck) {
            (0, 0) => Msg::CommonSave,
            (_, 0) => Msg::RequestGuardGo {
                count: number(movable),
            },
            (1.., _) if guard.moves_first => Msg::RequestGuardMoveThen {
                moved: number(movable),
                left: number(stuck),
            },
            (_, 1) => Msg::RequestGuardFix,
            _ => Msg::RequestGuardFixPlaces {
                count: number(stuck),
            },
        };
        let heading = |title: Msg, cx: &mut Context<Self>| {
            words(title.text(cx))
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
        };
        let movable_rows = self.guarded_rows(guard, asking, true, cx);
        let stuck_rows = self.guarded_rows(guard, asking, false, cx);
        let mut list = div()
            .id("guarded")
            .flex()
            .flex_col()
            .gap(px(8.))
            .flex_shrink(1.)
            .min_h(px(70.))
            .max_h(px(440.))
            .overflow_y_scroll();
        if let Some(rows) = movable_rows {
            if has_stuck {
                list = list.child(heading(Msg::RequestGuardMovable, cx));
            }
            list = list.child(rows);
        }
        if let Some(rows) = stuck_rows {
            list = list
                .child(heading(Msg::RequestGuardStuck, cx))
                .child(words(Msg::RequestGuardStuckAbout.text(cx)).text_color(tokens.muted))
                .child(rows);
        }
        let about = Msg::RequestGuardAbout {
            count: number(count),
            file: guard.file.to_string(),
        };
        let moves = Msg::RequestGuardMoves {
            group: guard.group.to_string(),
        };
        let mut modal = Modal::new(
            "guard",
            Msg::GuardTitle.text(cx),
            ModalKind::Question,
            &asking.focus,
        )
        .wide()
        .about(rich(&about, cx))
        .child(list);
        modal = modal.child(if movable > 0 {
            words(moves.text(cx))
                .my(px(12.))
                .text_color(tokens.muted)
                .into_any_element()
        } else {
            div().flex_none().h(px(12.)).into_any_element()
        });
        if movable + stuck > 0 {
            modal = modal.action(
                Button::new("save-as-it-is", Msg::GuardAsIs.text(cx))
                    .kind(ButtonKind::Danger)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen.send(as_it_is.clone(), cx);
                    })),
            );
        }
        modal
            .space()
            .action(
                Button::new("leave-guard", Msg::CommonCancel.text(cx)).on_click(
                    cx.listener(|screen, _, _, cx| screen.send(RequestCommand::LeaveQuestion, cx)),
                ),
            )
            .action(
                Button::new("move-and-save", go.text(cx))
                    .primary()
                    .safe(&asking.focus)
                    .on_click(cx.listener(move |screen, _, _, cx| {
                        screen.send(decided.clone(), cx);
                    })),
            )
            .into_any_element()
    }
}
