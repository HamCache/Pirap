use std::ops::Range;

use gix::diff::blob::{Algorithm, InternedInput, diff_with_slider_heuristics, sources::byte_lines};
use pirap_domain::{DiffLine, Hunk, LineDiff};

const CONTEXT: u32 = 3;

pub(super) fn line_diff(before: &[u8], now: &[u8], executable: Option<bool>) -> LineDiff {
    let input = InternedInput::new(byte_lines(before), byte_lines(now));
    let diff = diff_with_slider_heuristics(Algorithm::Myers, &input);
    let old_lines = Side::of(before);
    let new_lines = Side::of(now);
    let mut hunks: Vec<(Range<u32>, Range<u32>)> = Vec::new();
    let mut groups: Vec<Vec<(Range<u32>, Range<u32>)>> = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for hunk in diff.hunks() {
        added += hunk.after.len();
        removed += hunk.before.len();
        let is_near = hunks
            .last()
            .is_some_and(|(before, _)| hunk.before.start - before.end <= 2 * CONTEXT);
        if !is_near && !hunks.is_empty() {
            groups.push(std::mem::take(&mut hunks));
        }
        hunks.push((hunk.before, hunk.after));
    }
    if !hunks.is_empty() {
        groups.push(hunks);
    }
    let hunks = groups
        .into_iter()
        .map(|group| lines_of(&group, &old_lines, &new_lines))
        .collect();
    LineDiff {
        hunks,
        added,
        removed,
        executable,
    }
}

struct Side<'a> {
    lines: Vec<&'a [u8]>,
}

impl<'a> Side<'a> {
    fn of(text: &'a [u8]) -> Self {
        Self {
            lines: byte_lines(text).collect(),
        }
    }

    fn count(&self) -> u32 {
        u32::try_from(self.lines.len()).unwrap_or(u32::MAX)
    }

    fn text(&self, line: u32) -> (String, bool) {
        let line = usize::try_from(line).ok();
        let line = line.and_then(|line| self.lines.get(line)).copied();
        let line = line.unwrap_or_default();
        let without_end = line.strip_suffix(b"\n");
        let text = without_end.unwrap_or(line);
        let text = text.strip_suffix(b"\r").unwrap_or(text);
        (
            String::from_utf8_lossy(text).into_owned(),
            without_end.is_none(),
        )
    }
}

fn lines_of(group: &[(Range<u32>, Range<u32>)], old: &Side<'_>, new: &Side<'_>) -> Hunk {
    let mut lines = Vec::new();
    let push = |lines: &mut Vec<DiffLine>, line: DiffLine, is_without_end: bool| {
        lines.push(line);
        if is_without_end {
            lines.push(DiffLine::NoNewlineAtEnd);
        }
    };
    let context = |lines: &mut Vec<DiffLine>, before: Range<u32>, first_new: u32| {
        for (index, old_line) in (0..).zip(before) {
            let (text, is_without_end) = old.text(old_line);
            let line = DiffLine::Context {
                old: old_line + 1,
                new: first_new + index + 1,
                text,
            };
            push(lines, line, is_without_end);
        }
    };
    let Some((first_before, first_now)) = group.first() else {
        return Hunk { lines };
    };
    let lead = CONTEXT.min(first_before.start);
    let mut done_before = first_before.start - lead;
    let mut done_now = first_now.start - lead;
    for (before, now) in group {
        context(&mut lines, done_before..before.start, done_now);
        for line in before.clone() {
            let (text, is_without_end) = old.text(line);
            let removed = DiffLine::Removed {
                old: line + 1,
                text,
            };
            push(&mut lines, removed, is_without_end);
        }
        for line in now.clone() {
            let (text, is_without_end) = new.text(line);
            let added = DiffLine::Added {
                new: line + 1,
                text,
            };
            push(&mut lines, added, is_without_end);
        }
        (done_before, done_now) = (before.end, now.end);
    }
    let end = (done_before + CONTEXT).min(old.count());
    context(&mut lines, done_before..end, done_now);
    Hunk { lines }
}
