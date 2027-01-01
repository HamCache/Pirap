use gpui_kit::SharedString;
use pirap_application::ports::ScriptMoment;
use pirap_application::save_guard::{Finding, Remedy};
use pirap_domain::VarName;
use pirap_text::{Msg, digits};

use crate::screens::environment::desk::place_name;
use crate::screens::request::model::{GuardedField, GuardedValue, Spot};

const MASK: &str = "••••••••";

pub(super) fn guarded(finding: &Finding, names: &[VarName]) -> GuardedField {
    let lines = finding.masked_lines(MASK).into_iter();
    let lines: Vec<(usize, SharedString)> = lines.map(|(line, text)| (line, text.into())).collect();
    let line = lines.first().map_or(1, |(line, _)| *line);
    let (kind, name, spot) = described(finding, line);
    let mut secrets = finding.credentials();
    if secrets.is_empty() {
        secrets.push(finding.text());
    }
    let becomes = |index: usize| {
        let name = names.get(index)?;
        Some(SharedString::from(format!("{{{{{}}}}}", name.as_str())))
    };
    let values = secrets.into_iter().enumerate();
    GuardedField {
        kind,
        name,
        values: values
            .map(|(index, secret)| GuardedValue {
                secret,
                becomes: becomes(index),
            })
            .collect(),
        lines,
        spot,
        can_be_moved: finding.remedy != Remedy::EditByHand,
    }
}

fn written(text: &str) -> Msg {
    Msg::RequestGuardName {
        name: text.to_owned(),
    }
}

fn described(finding: &Finding, line: usize) -> (Msg, Msg, Option<Spot>) {
    let steps: Vec<&str> = finding.pointer().split('/').skip(1).collect();
    let field = written(&place_name(&finding.place));
    match steps[..] {
        ["scripts", script] => {
            let (moment, label) = match script {
                "before_request" => (ScriptMoment::BeforeRequest, "Pre-request"),
                _ => (ScriptMoment::AfterAnswer, "Post-response"),
            };
            let spot = u32::try_from(line).ok();
            let name = Msg::RequestGuardInLine {
                moment: label.to_owned(),
                line: digits(line as u64),
            };
            (
                written("Script"),
                name,
                spot.map(|line| Spot::Script { moment, line }),
            )
        }
        ["docs"] => {
            let line_name = Msg::RequestGuardLine {
                line: digits(line as u64),
            };
            (written("Docs"), line_name, Some(Spot::Docs { line }))
        }
        ["headers", row, "description"] => note("Headers", row, |row| Spot::HeaderNote { row }),
        ["params", row, "description"] => note("Params", row, |row| Spot::ParamNote { row }),
        ["body", "rows", row, "description"] => note("Body", row, |row| Spot::BodyNote { row }),
        [.., "description"] => (Msg::RequestGuardDescription, field, None),
        ["headers" | "header_sets", ..] => (written("Header"), field, None),
        ["params", ..] => (written("Param"), field, None),
        ["path_variables", ..] => (written("Path variable"), field, None),
        ["body", ..] => (written("Body"), field, None),
        ["auth", ..] => (written("Auth"), field, None),
        ["url"] => (written("URL"), field, None),
        _ => (written(""), field, None),
    }
}

fn note(section: &str, row: &str, spot: impl Fn(usize) -> Spot) -> (Msg, Msg, Option<Spot>) {
    let row: usize = row.parse().unwrap_or_default();
    let name = Msg::RequestGuardRow {
        section: section.to_owned(),
        row: digits(row as u64 + 1),
    };
    (Msg::RequestGuardDescription, name, Some(spot(row)))
}
