use std::ops::Range;

use pirap_domain::history::Change;
use pirap_domain::{Event, HistoryEntry, RedactedText, StoredBodies};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

pub(super) const MAX_BYTES: usize = 1_000_000;
const SHORT_TEXT: usize = 100;
const ROOM_FOR_BODIES: usize = 2_000;
const BEFORE_BODIES: &str = ",\"bodies\":";
const END: &str = "}\n";

pub(super) struct Line {
    pub(super) text: String,
    pub(super) head: usize,
}

#[derive(Serialize)]
struct CutLine<'a> {
    #[serde(flatten)]
    entry: &'a HistoryEntry,
    cut_from: usize,
}

pub(super) fn line_of(entry: &mut HistoryEntry) -> serde_json::Result<Line> {
    let Some(bodies) = entry.bodies.take() else {
        let text = head_of(entry, MAX_BYTES)? + "\n";
        let head = text.len();
        return Ok(Line { text, head });
    };
    let mut text = head_of(entry, MAX_BYTES - ROOM_FOR_BODIES)?;
    text.pop();
    let head = text.len();
    let room = MAX_BYTES - head - BEFORE_BODIES.len() - END.len();
    text += BEFORE_BODIES;
    text += &serde_json::to_string(&bodies.cut_to_json_bytes(room))?;
    text += END;
    Ok(Line { text, head })
}

#[derive(Deserialize)]
struct BodiesOf<'a> {
    #[serde(borrow, default)]
    bodies: Option<&'a RawValue>,
}

pub(super) fn length_of_the_head(line: &[u8]) -> usize {
    let found = serde_json::from_slice::<BodiesOf<'_>>(line).ok();
    let Some(bodies) = found.and_then(|found| found.bodies) else {
        return line.len();
    };
    let after = bodies.get().len() + END.len();
    let head = line.len().checked_sub(after + BEFORE_BODIES.len());
    head.filter(|head| {
        let rest = &line[*head..];
        rest.starts_with(BEFORE_BODIES.as_bytes()) && rest.ends_with(END.as_bytes())
    })
    .unwrap_or(line.len())
}

pub(super) fn bodies_in(line: &[u8]) -> serde_json::Result<Option<StoredBodies>> {
    let found = serde_json::from_slice::<BodiesOf<'_>>(line)?.bodies;
    found
        .map(|bodies| serde_json::from_str(bodies.get()))
        .transpose()
}

fn head_of(entry: &HistoryEntry, most: usize) -> serde_json::Result<String> {
    let whole = serde_json::to_string(entry)?;
    if whole.len() < most {
        return Ok(whole);
    }
    let entry = entry.clone().with_text_cut_to(most);
    cut_line(&entry, whole.len(), most)
}

fn cut_line(entry: &HistoryEntry, cut_from: usize, most: usize) -> serde_json::Result<String> {
    let written = |entry: &HistoryEntry| serde_json::to_string(&CutLine { entry, cut_from });
    let with_short_texts = |limit: usize| written(&entry.clone().with_text_cut_to(limit));
    if with_short_texts(SHORT_TEXT)?.len() < most {
        let limit = largest_that_fits(SHORT_TEXT..most, most, with_short_texts)?;
        return with_short_texts(limit);
    }
    let short = entry.clone().with_text_cut_to(SHORT_TEXT);
    let with_fewer_changes = |count: usize| {
        let mut fewer = short.clone();
        if let Some(changes) = changes_of(&mut fewer.event) {
            changes.truncate(count);
        }
        written(&fewer)
    };
    let all = changes_of(&mut short.clone().event).map_or(0, |changes| changes.len());
    let count = largest_that_fits(0..all, most, with_fewer_changes)?;
    with_fewer_changes(count)
}

fn largest_that_fits(
    sizes: Range<usize>,
    most: usize,
    line_at: impl Fn(usize) -> serde_json::Result<String>,
) -> serde_json::Result<usize> {
    let (mut fits, mut too_large) = (sizes.start, sizes.end);
    while too_large - fits > 1 {
        let middle = usize::midpoint(fits, too_large);
        if line_at(middle)?.len() < most {
            fits = middle;
        } else {
            too_large = middle;
        }
    }
    Ok(fits)
}

fn changes_of(event: &mut Event) -> Option<&mut Vec<Change<RedactedText>>> {
    match event {
        Event::EnvironmentSwitched { differences, .. } => Some(differences),
        Event::Saved { changes, .. } => Some(changes),
        Event::RequestSent { .. }
        | Event::VariableChanged { .. }
        | Event::SecretViewed { .. }
        | Event::SecretCopied { .. }
        | Event::BranchSwitched { .. }
        | Event::Imported { .. }
        | Event::Exported { .. }
        | Event::Deleted { .. }
        | Event::DraftDiscarded { .. }
        | Event::SettingChanged { .. }
        | Event::HistoryPruned { .. } => None,
    }
}
