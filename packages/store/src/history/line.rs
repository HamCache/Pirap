use pirap_domain::history::Change;
use pirap_domain::{Event, HistoryEntry, RedactedText};
use serde::Serialize;

pub(super) const MAX_BYTES: usize = 1_000_000;
const SHORT_TEXT: usize = 100;

#[derive(Serialize)]
struct CutLine<'a> {
    #[serde(flatten)]
    entry: &'a HistoryEntry,
    cut_from: usize,
}

pub(super) fn line_of(entry: &HistoryEntry) -> serde_json::Result<String> {
    let whole = serde_json::to_string(entry)?;
    if whole.len() < MAX_BYTES {
        return Ok(whole + "\n");
    }
    let entry = entry.clone().with_text_cut_to(MAX_BYTES);
    cut_line(&entry, whole.len()).map(|line| line + "\n")
}

fn cut_line(entry: &HistoryEntry, cut_from: usize) -> serde_json::Result<String> {
    let written = |entry: &HistoryEntry| serde_json::to_string(&CutLine { entry, cut_from });
    let with_short_texts = |limit: usize| written(&entry.clone().with_text_cut_to(limit));
    if with_short_texts(SHORT_TEXT)?.len() < MAX_BYTES {
        let limit = largest_that_fits(SHORT_TEXT, MAX_BYTES, with_short_texts)?;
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
    let count = largest_that_fits(0, all, with_fewer_changes)?;
    with_fewer_changes(count)
}

fn largest_that_fits(
    fits: usize,
    too_large: usize,
    line_at: impl Fn(usize) -> serde_json::Result<String>,
) -> serde_json::Result<usize> {
    let (mut fits, mut too_large) = (fits, too_large);
    while too_large - fits > 1 {
        let middle = usize::midpoint(fits, too_large);
        if line_at(middle)?.len() < MAX_BYTES {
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
