use std::collections::{HashMap, VecDeque};

use super::{KeyValue, RowValue};

const OFF: &str = "//";
const LINE_BREAKS: [char; 2] = ['\r', '\n'];

struct Line {
    is_on: bool,
    key: String,
    value: String,
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

fn unquoted(text: &str) -> Option<String> {
    text.starts_with('"')
        .then(|| serde_json::from_str(text).ok())
        .flatten()
}

fn is_one_trimmed_line(text: &str) -> bool {
    text.trim() == text && !text.contains(LINE_BREAKS)
}

fn is_plain_value(text: &str) -> bool {
    is_one_trimmed_line(text) && unquoted(text).is_none_or(|inside| is_plain_value(&inside))
}

fn is_plain_key(text: &str) -> bool {
    is_one_trimmed_line(text)
        && !text.contains([':', '\t'])
        && !text.starts_with(OFF)
        && !text.starts_with('"')
}

fn written(text: &str, is_plain: bool) -> String {
    if is_plain {
        text.to_owned()
    } else {
        quoted(text)
    }
}

fn line_of(row: &KeyValue) -> String {
    let off = if row.is_on { "" } else { OFF };
    let key = written(&row.key, is_plain_key(&row.key));
    let value = row.value.shown();
    let value = written(value, is_plain_value(value));
    format!("{off}{key}: {value}").trim_end().to_owned()
}

fn quoted_key(line: &str) -> Option<(String, &str)> {
    if !line.starts_with('"') {
        return None;
    }
    let mut strings = serde_json::Deserializer::from_str(line).into_iter::<String>();
    let key = strings.next()?.ok()?;
    let rest = line[strings.byte_offset()..].trim_start();
    if rest.is_empty() {
        return Some((key, rest));
    }
    rest.strip_prefix(':').map(|value| (key, value))
}

fn read_value(text: &str) -> String {
    let text = text.trim();
    unquoted(text)
        .filter(|inside| !is_plain_value(inside))
        .unwrap_or_else(|| text.to_owned())
}

fn split_at_the_colon(line: &str) -> (&str, &str) {
    let after_the_first = line
        .strip_prefix(':')
        .filter(|rest| rest.starts_with(|letter: char| letter.is_ascii_lowercase()))
        .and_then(|rest| rest.find(':'));
    match after_the_first {
        Some(colon) => (&line[..=colon], &line[colon + 2..]),
        None => line.split_once(':').unwrap_or((line, "")),
    }
}

fn read_line(line: &str) -> Line {
    let line = line.trim();
    let (is_on, line) = match line.strip_prefix(OFF) {
        Some(rest) => (false, rest.trim_start()),
        None => (true, line),
    };
    let (key, value) = quoted_key(line).unwrap_or_else(|| {
        let (key, value) = split_at_the_colon(line);
        (key.trim().to_owned(), value)
    });
    Line {
        is_on,
        key,
        value: read_value(value),
    }
}

fn read_lines(text: &str) -> Vec<Line> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(read_line)
        .collect()
}

struct Matching {
    old_of_line: Vec<Option<usize>>,
    is_taken: Vec<bool>,
}

impl Matching {
    fn pair(&mut self, line: usize, old: usize) {
        self.old_of_line[line] = Some(old);
        self.is_taken[old] = true;
    }

    fn pair_equal<'a, K: std::hash::Hash + Eq>(
        &mut self,
        lines: &'a [Line],
        rows: &'a [KeyValue],
        of_line: impl Fn(&'a Line) -> K,
        of_row: impl Fn(&'a KeyValue) -> K,
    ) {
        let mut waiting: HashMap<K, VecDeque<usize>> = HashMap::new();
        for (old, row) in rows.iter().enumerate() {
            if !self.is_taken[old] {
                waiting.entry(of_row(row)).or_default().push_back(old);
            }
        }
        for (index, line) in lines.iter().enumerate() {
            if self.old_of_line[index].is_some() {
                continue;
            }
            let old = waiting
                .get_mut(&of_line(line))
                .and_then(VecDeque::pop_front);
            if let Some(old) = old {
                self.pair(index, old);
            }
        }
    }

    fn pair_places(&mut self) {
        if self.old_of_line.len() != self.is_taken.len() {
            return;
        }
        for index in 0..self.is_taken.len() {
            if self.old_of_line[index].is_none() && !self.is_taken[index] {
                self.pair(index, index);
            }
        }
    }
}

fn matching(lines: &[Line], rows: &[KeyValue]) -> Vec<Option<usize>> {
    let mut matching = Matching {
        old_of_line: vec![None; lines.len()],
        is_taken: vec![false; rows.len()],
    };
    matching.pair_equal(
        lines,
        rows,
        |line| (line.is_on, line.key.as_str(), line.value.as_str()),
        |row| (row.is_on, row.key.as_str(), row.value.shown()),
    );
    matching.pair_equal(
        lines,
        rows,
        |line| line.key.as_str(),
        |row| row.key.as_str(),
    );
    matching.pair_places();
    matching.old_of_line
}

pub(super) fn as_text(rows: &[KeyValue]) -> String {
    let lines: Vec<String> = rows.iter().map(line_of).collect();
    lines.join("\n")
}

pub(super) struct Read {
    pub(super) rows: Vec<KeyValue>,
    pub(super) matched: Vec<Option<usize>>,
}

pub(super) fn with_text(rows: &[KeyValue], text: &str) -> Read {
    let lines = read_lines(text);
    let matched = matching(&lines, rows);
    let read = lines
        .into_iter()
        .zip(&matched)
        .map(|(line, old)| KeyValue {
            is_on: line.is_on,
            key: line.key,
            value: RowValue::Text(line.value),
            ..old.map_or_else(KeyValue::default, |old| rows[old].clone())
        })
        .collect();
    Read {
        rows: read,
        matched,
    }
}

fn is_written_as_text(first_cell: &str, line: &str) -> bool {
    let first_cell = first_cell.trim();
    first_cell.contains(": ")
        || first_cell.ends_with(':')
        || quoted_key(line.trim().trim_start_matches(OFF).trim_start()).is_some()
}

fn row_of_a_line(line: &str) -> KeyValue {
    let line = read_line(line);
    KeyValue {
        is_on: line.is_on,
        ..KeyValue::new(line.key, line.value)
    }
}

fn row_of_a_sheet(key: &str, cells: &str) -> KeyValue {
    let (value, about) = cells.split_once('\t').unwrap_or((cells, ""));
    let key = key.trim();
    let (is_on, key) = match key.strip_prefix(OFF) {
        Some(rest) => (false, rest.trim_start()),
        None => (true, key),
    };
    KeyValue {
        is_on,
        description: about.trim().to_owned(),
        ..KeyValue::new(key, value.trim())
    }
}

pub(super) fn pasted(text: &str) -> Vec<KeyValue> {
    let lines = text.lines().filter(|line| !line.trim().is_empty());
    lines
        .map(|line| match line.split_once('\t') {
            Some((first, cells)) if !is_written_as_text(first, line) => {
                row_of_a_sheet(first, cells)
            }
            Some(_) | None => row_of_a_line(line),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, value: &str, description: &str, origin: usize) -> KeyValue {
        KeyValue {
            description: description.to_owned(),
            origin: Some(origin),
            ..KeyValue::new(key, value)
        }
    }

    fn off(row: KeyValue) -> KeyValue {
        KeyValue {
            is_on: false,
            ..row
        }
    }

    #[test]
    fn a_name_that_starts_with_a_colon_keeps_it() {
        let read = |line| {
            let Line { key, value, .. } = read_line(line);
            (key, value)
        };
        for (line, key, value) in [
            (":authority: a.test", ":authority", "a.test"),
            (":path:/a:b", ":path", "/a:b"),
            (": authority: a", "", "authority: a"),
            (":authority", "", "authority"),
            (":", "", ""),
            ("url: http://a.test", "url", "http://a.test"),
        ] {
            assert_eq!(read(line), (key.to_owned(), value.to_owned()), "{line}");
        }
    }

    #[test]
    fn a_table_reads_as_plain_lines() {
        let rows = [
            row("notify", "true", "Send an email", 0),
            off(row("dry_run", "true", "", 1)),
            row("empty", "", "", 2),
            row("url", "http://localhost:3000", "", 3),
            row("If-None-Match", "\"abc\"", "", 4),
        ];
        assert_eq!(
            as_text(&rows),
            "notify: true\n//dry_run: true\nempty:\nurl: http://localhost:3000\nIf-None-Match: \"abc\""
        );
    }

    #[test]
    fn every_row_comes_back_exactly() {
        let texts = [
            "",
            "a",
            "a: b",
            ":authority",
            "//a",
            "\"a\"",
            "\"a",
            "\" a\"",
            "\"\\\" a\\\"\"",
            " a ",
            "a\nb",
            "a\r\nb",
            "a\\nb",
            "\\",
            "น้ำ: ผึ้ง",
            "{{a}}",
        ];
        let mut rows = Vec::new();
        for key in texts {
            for value in texts {
                rows.push(row(key, value, "about", rows.len()));
                rows.push(off(row(key, value, "", rows.len())));
            }
        }
        for one in &rows {
            let text = as_text(std::slice::from_ref(one));
            assert_eq!(text.lines().count(), 1, "{text}");
            let (key, value) = (&one.key, one.value.shown());
            let read = &with_text(&[], &text).rows[0];
            assert_eq!((&read.key, read.value.shown()), (key, value), "{text}");
            assert_eq!(read.is_on, one.is_on, "{text}");
        }
        assert_eq!(with_text(&rows, &as_text(&rows)).rows, rows);
    }

    #[test]
    fn a_description_stays_with_its_line() {
        let rows = [
            row("a", "1", "first", 0),
            row("b", "2", "second", 1),
            row("c", "3", "third", 2),
        ];
        let about = |text: &str| -> Vec<(String, String, Option<usize>)> {
            let read = with_text(&rows, text).rows.into_iter();
            read.map(|row| (row.key, row.description, row.origin))
                .collect()
        };
        let is =
            |key: &str, description: &str, origin| (key.to_owned(), description.to_owned(), origin);
        assert_eq!(
            about("c: 3\na: 1\nb: 2"),
            [
                is("c", "third", Some(2)),
                is("a", "first", Some(0)),
                is("b", "second", Some(1))
            ]
        );
        assert_eq!(
            about("a: 1\nnew: x\nb: 5\n\n//c: 3"),
            [
                is("a", "first", Some(0)),
                is("new", "", None),
                is("b", "second", Some(1)),
                is("c", "third", Some(2))
            ]
        );
        assert_eq!(
            about("a: 1\nrenamed: 2\nc: 3")[1],
            is("renamed", "second", Some(1))
        );
        assert_eq!(about("a: 1\nother: 9").len(), 2);
        assert_eq!(about("a: 1\nother: 9")[1], is("other", "", None));
    }

    #[test]
    fn rows_with_the_same_text_keep_their_order() {
        let rows = [row("tag", "x", "one", 0), row("tag", "x", "two", 1)];
        assert_eq!(with_text(&rows, "tag: x\ntag: x").rows, rows);
    }

    #[test]
    fn what_is_pasted_may_come_from_text_or_a_sheet() {
        let rows = pasted("Accept: */*\r\n//X-Debug: 1\n\nq\t{{term}}\tWhat to find\n");
        assert_eq!(
            rows,
            [
                KeyValue::new("Accept", "*/*"),
                off(KeyValue::new("X-Debug", "1")),
                KeyValue {
                    description: "What to find".to_owned(),
                    ..KeyValue::new("q", "{{term}}")
                }
            ]
        );
    }

    #[test]
    fn a_tab_makes_a_sheet_of_cells_only_when_the_line_is_not_written_as_text() {
        assert_eq!(
            pasted("Accept:\tapplication/json\nk: a\tb\n:authority\ta.test\n\"a: b\": c\td"),
            [
                KeyValue::new("Accept", "application/json"),
                KeyValue::new("k", "a\tb"),
                KeyValue::new(":authority", "a.test"),
                KeyValue::new("a: b", "c\td"),
            ]
        );
        assert_eq!(
            pasted("//X\t1\na\t1\tabout\tfourth"),
            [
                off(KeyValue::new("X", "1")),
                KeyValue {
                    description: "about\tfourth".to_owned(),
                    ..KeyValue::new("a", "1")
                }
            ]
        );
    }
}
