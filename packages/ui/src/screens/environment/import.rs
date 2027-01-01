use std::ops::Range;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, ListSizingBehavior, PathPromptOptions, Role,
    SharedString, div, px, uniform_list,
};
use pirap_components::{
    Button, Check, Choice, Columns, Dropdown, Note, Press, Track, code, notes, problem, words,
};
use pirap_domain::env_file::{ImportWarning, WarningReason};
use pirap_domain::{ImportKind, VarName};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::EnvironmentScreen;
use crate::screens::environment::model::{
    Compared, ImportModel, ImportProblem, ImportReason, ImportRow, Imported,
};
use crate::shared::Command;
use crate::shared::variables::{HIDDEN_VALUE, code_text};

const ROW: f32 = 42.;
const COLUMNS: Columns<5> = Columns {
    tracks: [
        Track::Fixed(54.),
        Track::Share(239.),
        Track::Share(239.),
        Track::Share(248.),
        Track::Fixed(143.),
    ],
    padding: 16.,
    gap: 0.,
};

fn kinds(cx: &App) -> Vec<Choice<ImportKind>> {
    [
        (
            ImportKind::Dotenv,
            Msg::ImportDotenv,
            Msg::ImportDotenvAbout,
        ),
        (ImportKind::Envrc, Msg::ImportEnvrc, Msg::ImportEnvrcAbout),
        (ImportKind::Cargo, Msg::ImportCargo, Msg::ImportCargoAbout),
        (
            ImportKind::Compose,
            Msg::ImportCompose,
            Msg::ImportComposeAbout,
        ),
        (ImportKind::Json, Msg::ImportJson, Msg::ImportJsonAbout),
        (ImportKind::Yaml, Msg::ImportYaml, Msg::ImportYamlAbout),
    ]
    .into_iter()
    .map(|(kind, title, about)| Choice::new(kind, title.text(cx), about.text(cx)))
    .collect()
}

fn reason(problem: &ImportProblem) -> Msg {
    match problem.reason {
        ImportReason::UnclosedQuote => Msg::ImportUnclosedQuote,
        ImportReason::UnclosedCommand => Msg::ImportUnclosedCommand,
        ImportReason::TextAfterQuote => Msg::ImportTextAfterQuote,
        ImportReason::EndsEarly => Msg::ImportEndsEarly,
        ImportReason::Syntax => Msg::ImportSyntax,
        ImportReason::WrongType => Msg::ImportWrongType,
        ImportReason::TooManyAliases => Msg::ImportTooManyAliases,
        ImportReason::NoServices => Msg::ImportNoServices,
        ImportReason::NotThisFormat => Msg::ImportNotThisFormat,
        ImportReason::NotAPair => Msg::ImportNotAPair,
        ImportReason::TooLarge => Msg::ImportTooLarge,
        ImportReason::TooDeep => Msg::ImportTooDeep,
        ImportReason::NotText => Msg::ImportNotText,
        ImportReason::Missing => Msg::ImportMissing,
        ImportReason::OutsideWorkspace => Msg::ImportOutside,
        ImportReason::NoPermission => Msg::ImportNoPermission,
        ImportReason::Unreadable => Msg::ImportUnreadable,
    }
}

const REFERENCE: &str = "${…}";

fn warning(warning: &ImportWarning) -> Msg {
    let name = || {
        let name = warning.name.as_ref();
        name.map(ToString::to_string).unwrap_or_default()
    };
    match warning.reason {
        WarningReason::ReferenceKeptAsText => Msg::ImportReference {
            name: name(),
            reference: REFERENCE.to_owned(),
        },
        WarningReason::CommandKeptAsText => Msg::ImportCommandText { name: name() },
        WarningReason::CommandSkipped if warning.name.is_some() => {
            Msg::ImportCommandValue { name: name() }
        }
        WarningReason::CommandSkipped => Msg::ImportCommand,
        WarningReason::AssignmentInsideBlockSkipped => Msg::ImportInBlock { name: name() },
        WarningReason::RepeatedName { first_line } => Msg::ImportRepeated {
            name: name(),
            line: first_line.to_string(),
        },
        WarningReason::NoValueInFile => Msg::ImportNoValue { name: name() },
        WarningReason::NullReadAsEmpty => Msg::ImportNull { name: name() },
        WarningReason::NestedValueSkipped => Msg::ImportNested { name: name() },
        WarningReason::NameSkipped(_) => Msg::ImportBadName,
        WarningReason::OtherFileNotRead => Msg::ImportEnvFile,
        WarningReason::OtherDocumentSkipped => Msg::ImportOtherDocument,
        WarningReason::FolderUnknown => Msg::ImportFolderUnknown { name: name() },
    }
}

impl EnvironmentScreen {
    fn choose_file(&mut self, kind: ImportKind, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(Msg::ImportOtherFile.text(cx)),
        });
        cx.spawn(async move |screen, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(file) = paths.into_iter().next()
            {
                let _ = screen.update(cx, |screen, cx| {
                    screen.ask_import(kind, Some(file), None, cx);
                });
            }
        })
        .detach();
    }

    fn import_source(&self, import: &ImportModel, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let label = |message: Msg| {
            words(message.text(cx))
                .text_size(px(12.))
                .text_color(tokens.muted)
        };
        let screen = cx.entity();
        let kind = import.kind.clone();
        let another = Msg::ImportOtherFile.text(cx);
        let service = (import.services.len() > 1).then(|| {
            let (screen, kind, file) = (cx.entity(), import.kind.clone(), import.file.clone());
            let choices = import
                .services
                .iter()
                .map(|service| {
                    Choice::new(
                        service.title.clone(),
                        service.title.clone().unwrap_or_default(),
                        Msg::CommonVariables {
                            count: digits(service.variables as u64),
                        }
                        .text(cx),
                    )
                })
                .collect();
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(200.))
                .gap(px(6.))
                .child(label(Msg::ImportService))
                .child(Dropdown::new(
                    "import-service",
                    Msg::ImportService.text(cx),
                    choices,
                    Some(&import.service),
                    move |service, _, cx| {
                        screen.update(cx, |screen, cx| {
                            let (kind, file) = (kind.clone(), Some(file.clone()));
                            screen.ask_import(kind, file, service.clone(), cx);
                        });
                    },
                ))
        });
        div()
            .flex()
            .flex_none()
            .gap(px(12.))
            .px(px(16.))
            .pt(px(14.))
            .pb(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(200.))
                    .gap(px(6.))
                    .child(label(Msg::ImportFrom))
                    .child(Dropdown::new(
                        "import-kind",
                        Msg::ImportFrom.text(cx),
                        kinds(cx),
                        Some(&import.kind),
                        move |kind, _, cx| {
                            screen.update(cx, |screen, cx| {
                                screen.ask_import(kind.clone(), None, None, cx);
                            });
                        },
                    )),
            )
            .children(service)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(label(Msg::ImportFile))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(36.))
                            .gap(px(8.))
                            .pl(px(12.))
                            .rounded(px(9.))
                            .border_1()
                            .border_color(tokens.line)
                            .bg(tokens.sunk)
                            .overflow_hidden()
                            .child(Icon::Folder.sized(16.).text_color(tokens.muted))
                            .child(code(import.shown_as.clone()).flex_1().min_w_0().truncate())
                            .child(
                                Press::new("choose-file", another.clone())
                                    .ring_inside()
                                    .h_full()
                                    .px(px(14.))
                                    .border_l_1()
                                    .border_color(tokens.line)
                                    .text_color(tokens.accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .hover(|style| style.bg(tokens.tint))
                                    .on_click(cx.listener(move |screen, _, _, cx| {
                                        screen.choose_file(kind.clone(), cx);
                                    }))
                                    .child(words(another).whitespace_nowrap()),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn import_row(&self, index: usize, row: &ImportRow, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let name = row.name.to_string();
        let (compared, ink, is_strong) = match row.compared {
            Compared::New => (Msg::ImportAdded, tokens.green, true),
            Compared::Changed => (Msg::ImportChanged, tokens.amber, true),
            Compared::Same => (Msg::ImportSame, tokens.muted, false),
        };
        let (chosen, labelled) = (row.name.clone(), row.name.clone());
        let (outbox, to_label) = (self.outbox.clone(), self.outbox.clone());
        let value = if row.is_secret {
            HIDDEN_VALUE.into()
        } else {
            SharedString::from(row.value.expose().to_owned())
        };
        COLUMNS
            .row()
            .id(("imported", index))
            .role(Role::Row)
            .h(px(ROW))
            .border_b_1()
            .border_color(tokens.line)
            .hover(|style| style.bg(tokens.sunk))
            .child(COLUMNS.cell(0).pl(px(4.)).child(Check::new(
                ("choose-imported", index),
                Msg::ImportSelectName { name: name.clone() }.text(cx),
                row.is_chosen,
                move |is_chosen, _, cx| {
                    let name = chosen.clone();
                    outbox.send(Command::ChooseImported { name, is_chosen }, cx);
                },
            )))
            .child(COLUMNS.cell(1).pr(px(12.)).child(code_text(name.clone())))
            .child(COLUMNS.cell(2).pr(px(12.)).child(code_text(value)))
            .child(
                COLUMNS.cell(3).child(
                    words(compared.text(cx))
                        .text_color(ink)
                        .when(is_strong, |text| text.font_weight(FontWeight::SEMIBOLD)),
                ),
            )
            .child(
                COLUMNS.cell(4).pl(px(4.)).child(
                    Check::new(
                        ("label-imported", index),
                        Msg::ImportSecretName { name }.text(cx),
                        row.is_secret,
                        move |is_secret, _, cx| {
                            let name = labelled.clone();
                            to_label.send(Command::LabelImported { name, is_secret }, cx);
                        },
                    )
                    .text(Msg::EnvironmentSecret.text(cx)),
                ),
            )
            .into_any_element()
    }

    pub(super) fn import(&mut self, import: &ImportModel, cx: &mut Context<Self>) -> AnyElement {
        let source = self.import_source(import, cx);
        let muted = tokens(cx).muted;
        let content = match &import.result {
            Imported::Reading | Imported::NoFile => {
                let message = if import.result == Imported::NoFile {
                    Msg::ImportChooseFirst
                } else {
                    Msg::CommonLoading
                };
                vec![
                    words(message.text(cx))
                        .px(px(16.))
                        .text_color(muted)
                        .into_any_element(),
                    leave_import(cx),
                ]
            }
            Imported::Rows {
                rows,
                warnings,
                gone,
            } => self.import_rows(rows, warnings, gone, cx),
            Imported::Problem(problem) => vec![self.import_problem(import, problem, cx)],
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(source)
            .children(content)
            .into_any_element()
    }

    fn import_rows(
        &self,
        rows: &[ImportRow],
        warnings: &[ImportWarning],
        gone: &[VarName],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let tokens = tokens(cx);
        let target = self.model.shown.as_ref().map_or_else(
            || Msg::EnvironmentNew.text(cx),
            |document| self.model.title(document),
        );
        let screen = cx.entity();
        let total = rows.len();
        let reach = self.import_reach.clone();
        let list = uniform_list("imported", total, move |range: Range<usize>, _, cx| {
            reach.rows(range, cx, |index, cx| {
                screen.update(cx, |screen, cx| {
                    let import = screen.model.import.as_ref()?;
                    let Imported::Rows { rows, .. } = &import.result else {
                        return None;
                    };
                    let row = rows.get(index)?.clone();
                    Some(screen.import_row(index, &row, cx))
                })
            })
        })
        .track_scroll(&self.import_scroll)
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .flex_shrink(1.)
        .min_h_0();
        let header = COLUMNS.header(
            [
                SharedString::default(),
                Msg::EnvironmentName.text(cx),
                Msg::EnvironmentValue.text(cx),
                Msg::ImportCompared {
                    name: target.to_string(),
                }
                .text(cx),
                Msg::EnvironmentKind.text(cx),
            ],
            32.,
            cx,
        );
        let chosen = rows.iter().filter(|row| row.is_chosen).count();
        let line = |message: Msg| {
            words(message.text(cx))
                .flex_none()
                .px(px(16.))
                .pt(px(10.))
                .text_color(tokens.muted)
                .into_any_element()
        };
        let mut content = vec![header.into_any_element()];
        if total == 0 {
            content.push(line(Msg::ImportNothing));
        } else {
            content.push(list.into_any_element());
            content.push(line(Msg::ImportLabels));
        }
        let count = |found: usize| digits(found as u64);
        let has_notes = !(warnings.is_empty() && gone.is_empty());
        if !warnings.is_empty() {
            let title = Msg::ImportLook {
                count: count(warnings.len()),
            };
            let lines = warnings.iter().map(|found| Note {
                line: Some(found.line),
                about: warning(found),
            });
            content.push(
                notes("import-warnings", &title, lines.collect(), cx)
                    .mx(px(16.))
                    .mt(px(20.))
                    .into_any_element(),
            );
        }
        if !gone.is_empty() {
            let title = Msg::ImportLookGone {
                count: count(gone.len()),
            };
            let lines = gone.iter().map(|name| Note {
                line: None,
                about: Msg::ImportGone {
                    name: name.to_string(),
                },
            });
            content.push(
                notes("import-gone", &title, lines.collect(), cx)
                    .mx(px(16.))
                    .mt(px(10.))
                    .into_any_element(),
            );
        }
        content.push(
            div()
                .flex()
                .flex_none()
                .justify_end()
                .gap(px(8.))
                .px(px(16.))
                .pt(px(if has_notes { 14. } else { 18. }))
                .pb(px(8.))
                .child(
                    Button::new("leave-import", Msg::CommonCancel.text(cx)).on_click(
                        cx.listener(|screen, _, _, cx| {
                            screen.outbox.send(Command::LeaveImport, cx)
                        }),
                    ),
                )
                .child(
                    Button::new(
                        "import-chosen",
                        Msg::ImportGo {
                            count: digits(chosen as u64),
                        }
                        .text(cx),
                    )
                    .primary()
                    .disabled(chosen == 0)
                    .on_click(
                        cx.listener(|screen, _, _, cx| screen.outbox.send(Command::Import, cx)),
                    ),
                )
                .into_any_element(),
        );
        content
    }

    fn import_problem(
        &self,
        import: &ImportModel,
        found: &ImportProblem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let file = import
            .file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = match found.line {
            Some(line) => Msg::ImportFailedLine {
                file,
                line: line.to_string(),
            },
            None => Msg::ImportFailed { file },
        };
        let about = Msg::ImportFix {
            reason: reason(found).text(cx).to_string(),
        };
        div()
            .mx(px(16.))
            .child(problem(
                "import-problem",
                title.text(cx),
                words(about.text(cx)).mb(px(10.)),
                Vec::new(),
                cx,
            ))
            .child(leave_import(cx))
            .into_any_element()
    }
}

fn leave_import(cx: &mut Context<EnvironmentScreen>) -> AnyElement {
    div()
        .flex()
        .justify_end()
        .pt(px(12.))
        .child(
            Button::new("leave-import", Msg::CommonCancel.text(cx)).on_click(
                cx.listener(|screen, _, _, cx| screen.outbox.send(Command::LeaveImport, cx)),
            ),
        )
        .into_any_element()
}
