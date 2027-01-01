use std::ops::Range;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, Role, SharedString, div, px, uniform_list};
use pirap_components::{
    Button, ButtonKind, Choice, Columns, Dropdown, Modal, ModalKind, Named as _, Note, Track,
    notes, problem, rich, words,
};
use pirap_domain::DocPath;
use pirap_domain::env_file::{ExportFormat, LeftOutReason};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::tokens;

use super::EnvironmentScreen;
use crate::screens::environment::model::{
    ExportModel, ExportProblem, ExportRow, ExportedAs, WriteFailure,
};
use crate::shared::variables::{code_text, marked, secret_label, this_mac_label};
use crate::shared::{Command, document_name};

const ROW: f32 = 32.;
const TALLEST: f32 = 262.;
const TALLEST_BESIDE_NOTES: f32 = 160.;
const COLUMNS: Columns<3> = Columns {
    tracks: [Track::Share(167.), Track::Share(233.), Track::Share(158.)],
    padding: 14.,
    gap: 0.,
};

fn file_name(document: &DocPath, format: ExportFormat) -> String {
    format!("{}{}", document_name(document), format.file_ending())
}

pub fn export_failure(problem: &ExportProblem) -> Msg {
    let path = problem.folder.display().to_string();
    match problem.failure {
        WriteFailure::ReadOnly => Msg::ExportReadOnly { path },
        WriteFailure::DiskFull => Msg::ExportDiskFull { path },
        WriteFailure::Other => Msg::ExportNotWritten { path },
    }
}

fn formats(cx: &App) -> Vec<Choice<ExportFormat>> {
    [
        (
            ExportFormat::Dotenv,
            Msg::ExportDotenv,
            Msg::ExportDotenvAbout,
        ),
        (ExportFormat::Json, Msg::ExportJson, Msg::ExportJsonAbout),
        (
            ExportFormat::Postman,
            Msg::ExportPostman,
            Msg::ExportPostmanAbout,
        ),
    ]
    .into_iter()
    .map(|(format, title, about)| Choice::new(format, title.text(cx), about.text(cx)))
    .collect()
}

impl EnvironmentScreen {
    fn change_export(&self, change: impl FnOnce(&mut ExportModel), cx: &mut Context<Self>) {
        if let (Some(mut export), Some(document)) =
            (self.model.export.clone(), self.model.shown.clone())
        {
            change(&mut export);
            let command = Command::PrepareExport {
                document,
                format: export.format,
                with_secrets: export.with_secrets,
            };
            self.outbox.send(command, cx);
        }
    }

    fn choose_destination(&mut self, document: DocPath, cx: &mut Context<Self>) {
        let Some(export) = &self.model.export else {
            return;
        };
        let (format, with_secrets) = (export.format, export.with_secrets);
        let folder = export
            .problem
            .as_ref()
            .map(|problem| problem.folder.clone())
            .or_else(|| std::env::home_dir().map(|home| home.join("Downloads")))
            .unwrap_or_default();
        let answer = cx.prompt_for_new_path(&folder, Some(&file_name(&document, format)));
        let outbox = self.outbox.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(file))) = answer.await {
                let command = Command::Export {
                    document,
                    format,
                    with_secrets,
                    file,
                };
                cx.update(|cx| outbox.send(command, cx));
            }
        })
        .detach();
    }

    pub(super) fn export_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let export = self.model.export.clone()?;
        let document = self.model.shown.clone()?;
        let focus = self.export.as_ref()?;
        let tokens = tokens(cx);
        let sensitive = export
            .rows
            .iter()
            .filter(|row| row.value.is_sensitive())
            .count();
        let real = export
            .rows
            .iter()
            .filter(|row| row.value.holds_a_secret())
            .count();
        let is_risky = export.with_secrets && real > 0;
        let shown_file = file_name(&document, export.format);
        let modal = Modal::new(
            "export-modal",
            Msg::ExportTitle {
                name: self.model.title(&document).to_string(),
            }
            .text(cx),
            ModalKind::Form,
            focus,
        )
        .wide()
        .about(words(Msg::ExportAbout.text(cx)));
        let (go, kind) = match (&export.problem, is_risky) {
            (Some(_), _) => (Msg::ExportAgain, ButtonKind::Primary),
            (None, true) => (Msg::ExportWithSecrets, ButtonKind::Danger),
            (None, false) => (Msg::ExportChoose, ButtonKind::Primary),
        };
        let choices = self.export_choices(&export, sensitive, cx);
        let status = export_status(sensitive, real, is_risky, cx);
        let trouble = export.problem.as_ref().map(|found| {
            let about = export_failure(found);
            let title = Msg::ExportFailed {
                file: shown_file.clone(),
            };
            problem(
                "export-problem",
                title.text(cx),
                rich(&about, cx),
                Vec::new(),
                cx,
            )
            .test_support()
            .px(px(14.))
            .py(px(11.))
            .mb(px(16.))
        });
        let summary = div()
            .flex()
            .justify_between()
            .mb(px(5.))
            .text_size(px(12.))
            .text_color(tokens.muted)
            .child(rich(&Msg::ExportWritesTo { file: shown_file }, cx))
            .child(words(
                Msg::CommonVariables {
                    count: digits(export.rows.len() as u64),
                }
                .text(cx),
            ));
        let left_out = left_out(&export, &self.model.title(&document), cx);
        let leave = Button::new("leave-export", Msg::CommonCancel.text(cx))
            .on_click(cx.listener(|screen, _, _, cx| screen.outbox.send(Command::LeaveExport, cx)));
        let go = Button::new("choose-destination", go.text(cx))
            .kind(kind)
            .on_click(cx.listener(move |screen, _, _, cx| {
                screen.choose_destination(document.clone(), cx);
            }));
        let (leave, go) = if is_risky {
            (leave.safe(focus), go)
        } else {
            (leave, go.safe(focus))
        };
        Some(
            modal
                .child(choices)
                .child(status)
                .child(summary)
                .child(export_table(&export, cx))
                .children(left_out)
                .children(trouble)
                .space()
                .action(leave)
                .action(go)
                .into_any_element(),
        )
    }

    fn export_choices(
        &self,
        export: &ExportModel,
        sensitive: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = tokens(cx).muted;
        let field = |label: SharedString, dropdown: AnyElement| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(5.))
                .child(words(label).text_size(px(12.)).text_color(muted))
                .child(dropdown)
        };
        let (to_format, to_secrets) = (cx.entity(), cx.entity());
        let format = field(
            Msg::ExportFormat.text(cx),
            Dropdown::new(
                "export-format",
                Msg::ExportFormat.text(cx),
                formats(cx),
                Some(&export.format),
                move |format, _, cx| {
                    let format = *format;
                    to_format.update(cx, |screen, cx| {
                        screen.change_export(|export| export.format = format, cx);
                    });
                },
            )
            .into_any_element(),
        );
        let secrets = (sensitive > 0).then(|| {
            let label = Msg::ExportSecrets {
                count: digits(sensitive as u64),
            }
            .text(cx);
            let choices = vec![
                Choice::new(
                    false,
                    Msg::ExportLeaveOut.text(cx),
                    Msg::ExportLeaveOutAbout.text(cx),
                ),
                Choice::new(
                    true,
                    Msg::ExportInclude.text(cx),
                    Msg::ExportIncludeAbout.text(cx),
                ),
            ];
            field(
                label.clone(),
                Dropdown::new(
                    "export-secrets",
                    label,
                    choices,
                    Some(&export.with_secrets),
                    move |with_secrets, _, cx| {
                        let with_secrets = *with_secrets;
                        to_secrets.update(cx, |screen, cx| {
                            screen.change_export(|export| export.with_secrets = with_secrets, cx);
                        });
                    },
                )
                .into_any_element(),
            )
        });
        div()
            .flex()
            .flex_none()
            .gap(px(12.))
            .mb(px(12.))
            .child(format)
            .children(secrets)
            .into_any_element()
    }
}

fn export_status(sensitive: usize, real: usize, is_risky: bool, cx: &App) -> AnyElement {
    let tokens = tokens(cx);
    let count = digits(sensitive as u64);
    let (icon, ink, title, about) = match (sensitive, is_risky) {
        (0, _) => (
            Icon::Check,
            tokens.green,
            Msg::ExportClean,
            Msg::ExportCleanAbout,
        ),
        (_, false) => (
            Icon::Lock,
            tokens.violet,
            Msg::ExportSafe,
            Msg::ExportSafeAbout { count },
        ),
        (_, true) => (
            Icon::Warning,
            tokens.red,
            Msg::ExportRisky {
                count: digits(real as u64),
            },
            Msg::ExportRiskyAbout,
        ),
    };
    let (edge, background, ink_of_about) = if is_risky {
        (tokens.red_edge, tokens.red_bg, tokens.ink)
    } else {
        (tokens.line, tokens.sunk, tokens.muted)
    };
    div()
        .id("export-status")
        .role(Role::Status)
        .named(title.text(cx))
        .flex()
        .flex_none()
        .gap(px(10.))
        .min_h(px(58.))
        .mb(px(14.))
        .px(px(14.))
        .py(px(9.))
        .rounded(px(10.))
        .border_1()
        .border_color(edge)
        .bg(background)
        .child(div().pt(px(2.)).child(icon.sized(16.).text_color(ink)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(title.text(cx)).font_weight(FontWeight::SEMIBOLD))
                .child(words(about.text(cx)).text_color(ink_of_about)),
        )
        .into_any_element()
}

fn format_name(format: ExportFormat, cx: &App) -> SharedString {
    match format {
        ExportFormat::Dotenv => Msg::ExportDotenv,
        ExportFormat::Json => Msg::ExportJson,
        ExportFormat::Postman => Msg::ExportPostman,
    }
    .text(cx)
}

fn left_out(export: &ExportModel, environment: &str, cx: &App) -> Option<AnyElement> {
    let names = &export.left_out;
    if names.is_empty() {
        return None;
    }
    let title = Msg::ExportLeftOut {
        count: digits(names.len() as u64),
    };
    let lines = names.iter().map(|left_out| {
        let name = left_out.name.to_string();
        Note {
            line: None,
            about: match left_out.reason {
                LeftOutReason::SwitchedOff => Msg::ExportSwitchedOff {
                    name,
                    environment: environment.to_owned(),
                },
                LeftOutReason::NameNotPossibleInFormat => Msg::ExportBadName {
                    name,
                    format: format_name(export.format, cx).to_string(),
                },
            },
        }
    });
    Some(
        notes("left-out", &title, lines.collect(), cx)
            .mb(px(16.))
            .into_any_element(),
    )
}

fn export_table(export: &ExportModel, cx: &App) -> AnyElement {
    let tokens = tokens(cx);
    let header = COLUMNS.header(
        [
            Msg::EnvironmentName.text(cx),
            Msg::ExportValue.text(cx),
            Msg::EnvironmentKind.text(cx),
        ],
        30.,
        cx,
    );
    let total = export.rows.len();
    let rows = export.rows.clone();
    let with_secrets = export.with_secrets;
    let tallest = if export.left_out.is_empty() {
        TALLEST
    } else {
        TALLEST_BESIDE_NOTES
    };
    let list = uniform_list("export-rows", total, move |range: Range<usize>, _, cx| {
        range
            .map(|index| {
                export_row(index, &rows[index], with_secrets, cx)
                    .when(index + 1 < total, |row| row.border_b_1())
            })
            .collect::<Vec<_>>()
    })
    .h(px((total as f32 * ROW).min(tallest)));
    div()
        .flex()
        .flex_col()
        .flex_none()
        .mb(px(16.))
        .overflow_hidden()
        .rounded(px(10.))
        .border_1()
        .border_color(tokens.line)
        .child(header)
        .child(list)
        .into_any_element()
}

fn export_row(
    index: usize,
    row: &ExportRow,
    with_secrets: bool,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let tokens = tokens(cx);
    let value = match &row.value {
        ExportedAs::Normal(value) | ExportedAs::ThisMacOnly(value) => {
            code_text(value.clone()).into_any_element()
        }
        ExportedAs::Secret { has_value: true } | ExportedAs::LikelyCredential if with_secrets => {
            words(Msg::ExportReal.text(cx))
                .text_color(tokens.red)
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element()
        }
        ExportedAs::Secret { .. } | ExportedAs::LikelyCredential => {
            words(Msg::ExportBlank.text(cx))
                .text_color(tokens.muted)
                .into_any_element()
        }
    };
    let kind = match &row.value {
        ExportedAs::Normal(_) => words(Msg::EnvironmentNormal.text(cx)).into_any_element(),
        ExportedAs::ThisMacOnly(_) => this_mac_label(cx),
        ExportedAs::Secret { .. } => secret_label(cx),
        ExportedAs::LikelyCredential => marked(Icon::Warning, Msg::ExportLikely, tokens.amber, cx),
    };
    COLUMNS
        .row()
        .id(("exported", index))
        .role(Role::Row)
        .h(px(ROW))
        .border_color(tokens.line)
        .child(
            COLUMNS
                .cell(0)
                .pr(px(8.))
                .child(code_text(row.name.to_string())),
        )
        .child(COLUMNS.cell(1).pr(px(8.)).child(value))
        .child(COLUMNS.cell(2).child(kind))
}
