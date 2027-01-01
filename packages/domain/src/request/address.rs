use std::ops::Range;

use super::Request;
use crate::document::HeaderEntry;
use crate::template::placeholders;
use crate::url_text::{UrlPart, parts_of};

const QUERY: char = '?';
const FRAGMENT: char = '#';

fn outside_names(text: &str, mark: char) -> Vec<usize> {
    let names: Vec<Range<usize>> = placeholders(text)
        .into_iter()
        .map(|name| name.range)
        .collect();
    let marks = text.match_indices(mark).map(|(at, _)| at);
    marks
        .filter(|at| !names.iter().any(|name| name.contains(at)))
        .collect()
}

fn cut_at(text: &str, mark: char) -> (&str, &str) {
    match outside_names(text, mark).first() {
        Some(&at) => text.split_at(at),
        None => (text, ""),
    }
}

fn escaped(text: &str, marks: &[(char, &str)]) -> String {
    let names = placeholders(text);
    let escape = |(at, letter): (usize, char)| {
        let is_in_a_name = names.iter().any(|name| name.range.contains(&at));
        let mark = marks.iter().find(|(mark, _)| *mark == letter);
        match mark {
            Some((_, escaped)) if !is_in_a_name => (*escaped).to_owned(),
            Some(_) | None => letter.to_string(),
        }
    };
    text.char_indices().map(escape).collect()
}

fn pairs(query: &str) -> Vec<(String, String)> {
    let mut start = 0;
    let mut pairs = Vec::new();
    let ends = outside_names(query, '&').into_iter();
    for end in ends.chain([query.len()]) {
        let pair = &query[start..end];
        start = end + 1;
        if pair.is_empty() {
            continue;
        }
        let (name, value) = cut_at(pair, '=');
        let value = value.strip_prefix('=').unwrap_or_default();
        pairs.push((name.to_owned(), value.to_owned()));
    }
    pairs
}

fn is_the_pair(row: &HeaderEntry, (name, value): &(String, String)) -> bool {
    row.name == *name && row.value == *value
}

fn rows_of(pairs: &[(String, String)], before: &[HeaderEntry]) -> Vec<HeaderEntry> {
    let shown: Vec<usize> = (0..before.len()).filter(|at| before[*at].enabled).collect();
    let most = shown.len().min(pairs.len());
    let same = |row: usize, pair: usize| is_the_pair(&before[shown[row]], &pairs[pair]);
    let first = (0..most).take_while(|at| same(*at, *at)).count();
    let last = (1..=most - first)
        .take_while(|from_end| same(shown.len() - from_end, pairs.len() - from_end))
        .count();
    let row_of = |pair: usize| {
        if pair >= pairs.len() - last {
            Some(shown[shown.len() - (pairs.len() - pair)])
        } else if pair < shown.len() - last {
            Some(shown[pair])
        } else {
            None
        }
    };
    let mut rows = Vec::new();
    let mut next = 0;
    let mut keep_hidden_until = |end: usize, rows: &mut Vec<HeaderEntry>| {
        let hidden = before[next.min(end)..end].iter().filter(|row| !row.enabled);
        rows.extend(hidden.cloned());
        next = next.max(end);
    };
    for (at, (name, value)) in pairs.iter().enumerate() {
        match row_of(at) {
            Some(row) => {
                keep_hidden_until(row, &mut rows);
                rows.push(HeaderEntry {
                    name: name.clone(),
                    value: value.clone(),
                    ..before[row].clone()
                });
            }
            None => rows.push(HeaderEntry::new(name, value)),
        }
    }
    keep_hidden_until(before.len(), &mut rows);
    rows
}

fn path_names(url: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for part in parts_of(url) {
        if let UrlPart::PathVariable(name) = part
            && !names.iter().any(|known| known == name)
        {
            names.push(name.to_owned());
        }
    }
    names
}

fn path_rows(names: &[String], before: &[HeaderEntry]) -> Vec<HeaderEntry> {
    let has_the_same_number = names.len() == before.len();
    let row = |(at, name): (usize, &String)| {
        let known = before.iter().find(|row| row.name == *name);
        let renamed = || before.get(at).filter(|_| has_the_same_number);
        let row = known.or_else(renamed).cloned();
        HeaderEntry {
            name: name.clone(),
            ..row.unwrap_or_else(|| HeaderEntry::new("", ""))
        }
    };
    names.iter().enumerate().map(row).collect()
}

impl Request {
    pub fn address_line(&self) -> String {
        let (before, fragment) = cut_at(&self.url, FRAGMENT);
        let mut line = before.to_owned();
        let mut mark = if cut_at(before, QUERY).1.is_empty() {
            QUERY
        } else {
            '&'
        };
        for row in self.params.iter().filter(|row| row.enabled) {
            if row.name.is_empty() && row.value.is_empty() {
                continue;
            }
            line.push(mark);
            line += &escaped(&row.name, &[('&', "%26"), ('#', "%23"), ('=', "%3D")]);
            if !row.value.is_empty() {
                line.push('=');
                line += &escaped(&row.value, &[('&', "%26"), ('#', "%23")]);
            }
            mark = '&';
        }
        line + fragment
    }

    pub fn type_address(&mut self, line: &str) {
        let (before, fragment) = cut_at(line, FRAGMENT);
        let (address, query) = cut_at(before, QUERY);
        let query = query.strip_prefix(QUERY).unwrap_or_default();
        self.url = format!("{address}{fragment}");
        self.params = rows_of(&pairs(query), &self.params);
        self.path_variables = path_rows(&path_names(&self.url), &self.path_variables);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, value: &str, enabled: bool) -> HeaderEntry {
        HeaderEntry {
            enabled,
            description: format!("about {name}"),
            ..HeaderEntry::new(name, value)
        }
    }

    fn list() -> Request {
        Request {
            url: "{{base_url}}/orders#top".to_owned(),
            params: vec![
                row("hidden", "1", false),
                row("status", "pending", true),
                row("dry_run", "true", false),
                row("after", "{{a?b&c}}", true),
            ],
            ..Request::default()
        }
    }

    fn shown(request: &Request) -> Vec<String> {
        let row = |row: &HeaderEntry| {
            let off = if row.enabled { "" } else { "//" };
            format!("{off}{}={} {}", row.name, row.value, row.description)
        };
        request.params.iter().map(row).collect()
    }

    #[test]
    fn the_line_shows_the_rows_that_are_on() {
        let mut request = list();
        let line = "{{base_url}}/orders?status=pending&after={{a?b&c}}#top";
        assert_eq!(request.address_line(), line);
        request.type_address(line);
        assert_eq!(request, list());
    }

    #[test]
    fn typing_in_the_line_keeps_the_other_rows_and_their_descriptions() {
        let mut request = list();
        request.type_address("{{base_url}}/orders?status=paid&page=2&after={{a?b&c}}");
        assert_eq!(
            shown(&request),
            [
                "//hidden=1 about hidden",
                "status=paid about status",
                "page=2 ",
                "//dry_run=true about dry_run",
                "after={{a?b&c}} about after",
            ]
        );
        request.type_address("{{base_url}}/orders?after={{a?b&c}}");
        assert_eq!(
            shown(&request),
            [
                "//hidden=1 about hidden",
                "//dry_run=true about dry_run",
                "after={{a?b&c}} about after",
            ]
        );
        request.type_address("{{base_url}}/orders");
        assert_eq!(shown(&request).len(), 2);
        assert_eq!(request.url, "{{base_url}}/orders");
    }

    #[test]
    fn a_value_with_the_marks_of_a_query_stays_one_row() {
        let mut request = Request {
            url: "a.test".to_owned(),
            params: vec![HeaderEntry::new("q", "a&b=c#d")],
            ..Request::default()
        };
        let line = request.address_line();
        assert_eq!(line, "a.test?q=a%26b=c%23d");
        request.type_address(&line);
        assert_eq!(request.params, [HeaderEntry::new("q", "a%26b=c%23d")]);
        assert_eq!(request.address_line(), line);
    }

    #[test]
    fn a_path_variable_keeps_its_value_while_it_is_renamed() {
        let mut request = Request::default();
        request.type_address("http://a.test/orders/:id/items/:item");
        let names = |request: &Request| -> Vec<String> {
            let rows = request.path_variables.iter();
            rows.map(|row| format!("{}={}", row.name, row.value))
                .collect()
        };
        assert_eq!(names(&request), ["id=", "item="]);
        request.path_variables[0].value = "7".to_owned();
        request.type_address("http://a.test/orders/:order/items/:item");
        assert_eq!(names(&request), ["order=7", "item="]);
        request.type_address("http://a.test/orders/:order");
        assert_eq!(names(&request), ["order=7"]);
    }
}
