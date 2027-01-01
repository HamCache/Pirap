use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, ListHorizontalSizingBehavior, Role, SharedString,
    TextRun, Window, black, div, px, uniform_list,
};
use pirap_components::{Button, Named as _, Notice, code, rich, words};
use pirap_icons::Icon;
use pirap_text::{Msg, digits};
use pirap_themes::{code_font, tokens};

use super::GitScreen;
use crate::screens::git::model::{ChangedFile, Diff, DiffRow, FileChoice, Lines};
use crate::shared::{Command, as_written};

pub(super) const LINE: f32 = 22.;
const NUMBER_WIDTH: f32 = 44.;
const SIGN_WIDTH: f32 = 22.;
const TAB: &str = "    ";
const LONGEST: usize = 2_000;
const TEXT: f32 = 12.5;
const MEASURED: usize = 8;
const SHRINKS_FIRST: f32 = 1_000.;
const MINUS: &str = "−";

pub(super) fn widest(rows: &[DiffRow], window: &Window) -> usize {
    let width = |row: &usize| width_of(rows[*row].text(), window);
    let likely = likely_widest(rows).into_iter();
    likely
        .max_by(|one, other| width(one).total_cmp(&width(other)))
        .unwrap_or(0)
}

fn width_of(text: &str, window: &Window) -> f32 {
    let line = shown_line(text);
    let run = TextRun {
        len: line.len(),
        font: code_font(),
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let system = window.text_system();
    f32::from(system.shape_line(line, px(TEXT), &[run], None).width)
}

fn likely_widest(rows: &[DiffRow]) -> Vec<usize> {
    let mut plain: Option<(usize, usize)> = None;
    let mut others = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let text = row.text();
        let is_plain = |letter: u8| letter == b'\t' || (b' '..=b'~').contains(&letter);
        if text.bytes().all(is_plain) {
            let tabs = text.bytes().filter(|letter| *letter == b'\t').count();
            let columns = text.len() + tabs * (TAB.len() - 1);
            if plain.is_none_or(|(most, _)| columns > most) {
                plain = Some((columns, index));
            }
        } else {
            others.push((shown_line(text).chars().map(columns_of).sum(), index));
        }
    }
    others.sort_unstable_by_key(|(columns, _): &(usize, usize)| Reverse(*columns));
    others.truncate(MEASURED);
    plain
        .into_iter()
        .chain(others)
        .map(|(_, row)| row)
        .collect()
}

fn columns_of(letter: char) -> usize {
    match letter {
        '\u{300}'..='\u{36f}'
        | '\u{e31}'
        | '\u{e34}'..='\u{e3a}'
        | '\u{e47}'..='\u{e4e}'
        | '\u{fe00}'..='\u{fe0f}' => 0,
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff00}'..='\u{ff60}'
        | '\u{1f000}'..='\u{3fffd}' => 2,
        _ => 1,
    }
}

fn shown_line(text: &str) -> SharedString {
    let whole = text.replace('\t', TAB);
    match whole.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", as_written(&whole[..end])).into(),
        None => as_written(&whole),
    }
}

fn summary(file: Option<&ChangedFile>, diff: &Diff) -> Vec<Msg> {
    let renamed = file.and_then(|file| file.renamed_from.as_ref());
    let from = renamed.map(|path| Msg::GitRenamedFrom {
        path: as_written(path.as_str()).to_string(),
    });
    let lines = match diff {
        Diff::Lines(lines) => lines_of(lines),
        Diff::Loading
        | Diff::Binary
        | Diff::TooLarge
        | Diff::NeedsFilter(_)
        | Diff::CannotConvertLineEnds
        | Diff::CannotConvertEncoding(_)
        | Diff::Repository
        | Diff::Private
        | Diff::Unreadable => None,
    };
    let mode = match diff {
        Diff::Lines(lines) => lines.executable.map(|is_executable| {
            if is_executable {
                Msg::GitMadeExecutable
            } else {
                Msg::GitMadePlain
            }
        }),
        _ => None,
    };
    from.into_iter().chain(lines).chain(mode).collect()
}

fn lines_of(lines: &Lines) -> Option<Msg> {
    let (added, removed) = (digits(lines.added as u64), digits(lines.removed as u64));
    match (lines.added, lines.removed) {
        (0, 0) => None,
        (_, 0) => Some(Msg::GitLinesAdded { count: added }),
        (0, _) => Some(Msg::GitLinesRemoved { count: removed }),
        (_, _) => Some(Msg::GitLinesBoth {
            count: added,
            removed,
        }),
    }
}

fn line(row: &DiffRow, cx: &App) -> AnyElement {
    let tokens = tokens(cx);
    let (old, new, sign, text) = match row {
        DiffRow::Same { old, new, text } => (Some(old), Some(new), "", text),
        DiffRow::Added { new, text } => (None, Some(new), "+", text),
        DiffRow::Removed { old, text } => (Some(old), None, MINUS, text),
        DiffRow::Skipped { .. } | DiffRow::NoLineEnd => {
            let text = match row {
                DiffRow::Skipped { lines } => Msg::GitSkipped {
                    count: digits(*lines),
                },
                _ => Msg::GitNoNewline,
            };
            return div()
                .flex()
                .items_center()
                .h(px(LINE))
                .min_w_full()
                .pl(px(2. * NUMBER_WIDTH + SIGN_WIDTH))
                .bg(tokens.sunk)
                .text_size(px(12.))
                .text_color(tokens.muted)
                .child(words(text.text(cx)).whitespace_nowrap())
                .into_any_element();
        }
    };
    let number = |number: Option<&u32>| {
        code(number.map(u32::to_string).unwrap_or_default())
            .flex_none()
            .w(px(NUMBER_WIDTH))
            .pr(px(10.))
            .text_right()
            .text_size(px(12.))
            .text_color(tokens.muted)
    };
    let (ink, background) = match row {
        DiffRow::Added { .. } => (tokens.accent, Some(tokens.tint)),
        DiffRow::Removed { .. } => (tokens.red, Some(tokens.red_bg)),
        DiffRow::Same { .. } | DiffRow::Skipped { .. } | DiffRow::NoLineEnd => (tokens.ink, None),
    };
    div()
        .flex()
        .h(px(LINE))
        .min_w_full()
        .line_height(px(LINE))
        .when_some(background, |line, background| line.bg(background))
        .child(number(old))
        .child(number(new))
        .child(
            code(sign)
                .flex_none()
                .w(px(SIGN_WIDTH))
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink),
        )
        .child(
            code(shown_line(text))
                .flex_none()
                .pr(px(16.))
                .text_size(px(TEXT))
                .whitespace_nowrap(),
        )
        .into_any_element()
}

impl GitScreen {
    pub(super) fn file(
        &self,
        choice: &FileChoice,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let opened = self.model.opened.as_ref();
        let diff = opened
            .filter(|opened| opened.choice == *choice)
            .map_or(Diff::Loading, |opened| opened.diff.clone());
        let file = self.model.files.find(choice.side, &choice.path);
        let header = self.file_header(choice, file, &diff, cx);
        let body = match diff {
            Diff::Loading => div().flex_1().into_any_element(),
            Diff::Lines(lines) if lines.rows.is_empty() => {
                super::hint(&Msg::GitNoLines, cx).into_any_element()
            }
            Diff::Lines(lines) => self.lines(choice, lines.rows, window, cx),
            Diff::Binary => {
                Notice::new(Msg::GitBinary.text(cx), Msg::GitBinaryAbout).into_any_element()
            }
            Diff::TooLarge => {
                Notice::new(Msg::GitTooLarge.text(cx), Msg::GitTooLargeAbout).into_any_element()
            }
            Diff::NeedsFilter(filter) => {
                let about = Msg::GitNeedsFilterAbout {
                    filter: as_written(&filter).to_string(),
                };
                Notice::new(Msg::GitNeedsFilter.text(cx), about).into_any_element()
            }
            Diff::CannotConvertLineEnds => {
                let title = Msg::GitCannotConvert.text(cx);
                Notice::new(title, Msg::GitCannotConvertLineEnds).into_any_element()
            }
            Diff::CannotConvertEncoding(encoding) => {
                let encoding = as_written(&encoding).to_string();
                let title = Msg::GitCannotConvert.text(cx);
                Notice::new(title, Msg::GitCannotConvertEncoding { encoding }).into_any_element()
            }
            Diff::Repository => {
                let title = Msg::GitInnerRepository.text(cx);
                Notice::new(title, Msg::GitInnerRepositoryAbout).into_any_element()
            }
            Diff::Private => {
                Notice::new(Msg::GitPrivate.text(cx), Msg::GitPrivateAbout).into_any_element()
            }
            Diff::Unreadable => {
                Notice::new(Msg::GitDiffUnreadable.text(cx), Msg::GitDiffUnreadableAbout)
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(header)
            .child(body)
            .into_any_element()
    }

    fn file_header(
        &self,
        choice: &FileChoice,
        file: Option<&ChangedFile>,
        diff: &Diff,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tokens = tokens(cx);
        let editor = Button::new("open-changed-file", Msg::BranchOpenEditor.text(cx))
            .icon(Icon::Code)
            .on_click(cx.listener(|screen, _, _, cx| {
                screen.outbox.send(Command::OpenEditor, cx);
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(12.))
            .border_b_1()
            .border_color(tokens.line)
            .child(
                code(as_written(choice.path.as_str()))
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .children(summary(file, diff).iter().map(|text| {
                let is_an_old_path = matches!(text, Msg::GitRenamedFrom { .. });
                rich(text, cx)
                    .flex_none()
                    .when(is_an_old_path, |path| {
                        path.flex_shrink(SHRINKS_FIRST).min_w_0()
                    })
                    .max_w(px(360.))
                    .truncate()
                    .text_color(tokens.muted)
            }))
            .child(div().flex_1())
            .child(div().flex_none().child(editor))
    }

    fn lines(
        &self,
        choice: &FileChoice,
        rows: Arc<[DiffRow]>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = Msg::GitChangesIn {
            name: as_written(choice.path.name()).to_string(),
        };
        let list = uniform_list(
            "diff-lines",
            rows.len(),
            move |range: Range<usize>, _, cx| range.map(|index| line(&rows[index], cx)).collect(),
        )
        .with_width_from_item(Some(self.widest_line))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.diff_scroll)
        .size_full()
        .py(px(6.));
        let frame = div()
            .id("diff")
            .role(Role::Region)
            .named(label.text(cx))
            .flex_1()
            .min_h_0();
        self.diff_keys
            .around(
                frame,
                &self.diff_scroll,
                list.into_any_element(),
                window,
                cx,
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn added(text: &str) -> DiffRow {
        DiffRow::Added {
            new: 1,
            text: text.to_owned().into(),
        }
    }

    #[test]
    fn the_lines_that_can_be_the_widest_are_measured() {
        let rows = [added("ab"), added("abcd"), DiffRow::Skipped { lines: 3 }];
        assert_eq!(likely_widest(&rows), [1]);
        assert!(likely_widest(&[]).is_empty());
        let tabs = [added("abcdefgh"), added("\t\ta")];
        assert_eq!(likely_widest(&tabs), [1]);
        let mut many = vec![added("ที่ที่"), added("กกกก"), added("漢漢漢")];
        many.extend((0..MEASURED).map(|_| added("กก")));
        let likely = likely_widest(&many);
        assert_eq!((likely[..2].to_vec(), likely.len()), (vec![2, 1], MEASURED));
    }

    #[test]
    fn a_line_shows_what_would_be_hidden_and_never_takes_the_whole_memory() {
        assert_eq!(shown_line("\ta\u{202e}b"), "    a\\u{202e}b");
        let long = "ก".repeat(LONGEST + 5);
        assert_eq!(shown_line(&long).chars().count(), LONGEST + 1);
    }

    #[test]
    fn the_summary_counts_only_what_there_is() {
        let of = |rows: Vec<DiffRow>| summary(None, &Diff::Lines(Lines::new(rows)));
        let removed = DiffRow::Removed {
            old: 1,
            text: "x".into(),
        };
        let count = "1".to_owned();
        assert_eq!(of(Vec::new()), []);
        assert_eq!(
            of(vec![added("x")]),
            [Msg::GitLinesAdded {
                count: count.clone()
            }]
        );
        assert_eq!(
            of(vec![removed.clone()]),
            [Msg::GitLinesRemoved {
                count: count.clone()
            }]
        );
        let removed_too = Msg::GitLinesBoth {
            count: count.clone(),
            removed: count,
        };
        assert_eq!(of(vec![added("x"), removed]), [removed_too]);
    }
}
