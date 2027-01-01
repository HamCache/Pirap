use std::ops::Range;

use markdown::mdast::Node;

use super::MarkdownTool;

const DEEPEST_HEADING: usize = 3;
const SHORTEST_FENCE: usize = 3;
const NEW_ADDRESS: &str = "https://";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Samples {
    pub(super) text: String,
    pub(super) code: String,
    pub(super) name: String,
    pub(super) meaning: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Edit {
    pub(super) range: Range<usize>,
    pub(super) text: String,
    pub(super) selected: Range<usize>,
}

pub(super) fn edit(
    tool: MarkdownTool,
    text: &str,
    selected: Range<usize>,
    samples: &Samples,
) -> Edit {
    let page = Page { text, selected };
    match tool {
        MarkdownTool::Heading => page.with_lines(deeper_headings),
        MarkdownTool::Bold => page.with_stars(Stars::Bold, &samples.text),
        MarkdownTool::Italic => page.with_stars(Stars::Italic, &samples.text),
        MarkdownTool::Code => page.with_ticks(&samples.code),
        MarkdownTool::Bullets => page.with_lines(|lines| as_list(lines, ListKind::Bullets)),
        MarkdownTool::Numbers => page.with_lines(|lines| as_list(lines, ListKind::Numbers)),
        MarkdownTool::Checklist => page.with_lines(|lines| as_list(lines, ListKind::Checklist)),
        MarkdownTool::Quote => page.with_lines(quoted),
        MarkdownTool::Link => page.with_a_link(&samples.text),
        MarkdownTool::Table => page.with_a_table(samples),
        MarkdownTool::CodeBlock => page.with_a_code_block(),
    }
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn heading_mark(line: &str) -> (usize, usize) {
    let level = line.len() - line.trim_start_matches('#').len();
    let after = &line[level..];
    match (level, after.chars().next()) {
        (1..=6, None) => (level, level),
        (1..=6, Some(' ' | '\t')) => (level, level + 1),
        _ => (0, 0),
    }
}

fn deeper_headings(lines: &[&str]) -> Vec<String> {
    let first = lines.iter().find(|line| !is_blank(line));
    let (level, _) = first.map_or((0, 0), |line| heading_mark(line));
    let next = if level < DEEPEST_HEADING {
        level + 1
    } else {
        0
    };
    let is_only_blank = first.is_none();
    let head = |line: &&str| {
        if is_blank(line) && !is_only_blank {
            return (*line).to_owned();
        }
        let (_, mark) = heading_mark(line);
        let gap = if next == 0 { "" } else { " " };
        format!("{}{gap}{}", "#".repeat(next), &line[mark..])
    };
    lines.iter().map(head).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Bullets,
    Numbers,
    Checklist,
}

fn list_mark(line: &str) -> Option<(ListKind, usize)> {
    if let Some(rest) = line.strip_prefix(['-', '*', '+']) {
        let rest = rest.strip_prefix(' ')?;
        let box_of = ["[ ] ", "[x] ", "[X] "];
        return Some(if box_of.iter().any(|one| rest.starts_with(one)) {
            (ListKind::Checklist, 6)
        } else {
            (ListKind::Bullets, 2)
        });
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let is_numbered = digits > 0 && matches!(line.get(digits..digits + 2), Some(". " | ") "));
    is_numbered.then_some((ListKind::Numbers, digits + 2))
}

fn as_list(lines: &[&str], kind: ListKind) -> Vec<String> {
    let is_only_blank = lines.iter().all(|line| is_blank(line));
    let is_used = |line: &str| is_only_blank || !is_blank(line);
    let is_already = |line: &&str| {
        let mark = list_mark(&line[indent_of(line)..]);
        mark.is_some_and(|(found, _)| found == kind)
    };
    let mut used = lines.iter().filter(|line| is_used(line));
    let is_undone = used.all(is_already);
    let mut number = 0;
    let marked = |line: &&str| {
        if !is_used(line) {
            return (*line).to_owned();
        }
        let (indent, rest) = line.split_at(indent_of(line));
        let rest = &rest[list_mark(rest).map_or(0, |(_, length)| length)..];
        number += 1;
        let mark = match kind {
            _ if is_undone => String::new(),
            ListKind::Bullets => "- ".to_owned(),
            ListKind::Numbers => format!("{number}. "),
            ListKind::Checklist => "- [ ] ".to_owned(),
        };
        format!("{indent}{mark}{rest}")
    };
    lines.iter().map(marked).collect()
}

fn quoted(lines: &[&str]) -> Vec<String> {
    let is_undone = lines.iter().all(|line| line.starts_with('>'));
    let marked = |line: &&str| {
        if is_undone {
            let rest = line.strip_prefix('>').unwrap_or(line);
            return rest.strip_prefix(' ').unwrap_or(rest).to_owned();
        }
        if is_blank(line) && lines.len() > 1 {
            return ">".to_owned();
        }
        format!("> {line}")
    };
    lines.iter().map(marked).collect()
}

fn mark_before_the_words(line: &str) -> usize {
    let mut start = indent_of(line);
    while line[start..].starts_with('>') {
        start += 1;
        start += indent_of(&line[start..]);
    }
    let (_, heading) = heading_mark(&line[start..]);
    let list = list_mark(&line[start..]).map_or(0, |(_, length)| length);
    start + heading.max(list)
}

fn run_at_the_start(text: &str, letter: char) -> usize {
    text.len() - text.trim_start_matches(letter).len()
}

fn run_at_the_end(text: &str, letter: char) -> usize {
    text.len() - text.trim_end_matches(letter).len()
}

fn longest_run(text: &str, letter: char) -> usize {
    let runs = text.split(|one| one != letter);
    runs.map(str::len).max().unwrap_or_default()
}

fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let part = &text[range.clone()];
    let start = range.start + part.len() - part.trim_start().len();
    let end = start + part.trim().len();
    start..end
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stars {
    Bold,
    Italic,
}

impl Stars {
    fn count(self) -> usize {
        match self {
            Self::Bold => 2,
            Self::Italic => 1,
        }
    }

    fn are_inside(self, words: &str) -> bool {
        let run = run_at_the_start(words, '*').min(run_at_the_end(words, '*'));
        run >= self.count() && self.wraps_all_of(words)
    }

    fn wraps_all_of(self, words: &str) -> bool {
        let mut part = only_part(words);
        while let Some(node) = part {
            let inner = match (self, node) {
                (Self::Bold, Node::Strong(_)) | (Self::Italic, Node::Emphasis(_)) => return true,
                (_, Node::Strong(strong)) => strong.children,
                (_, Node::Emphasis(emphasis)) => emphasis.children,
                _ => return false,
            };
            part = only_one(inner);
        }
        false
    }
}

fn only_one(mut nodes: Vec<Node>) -> Option<Node> {
    (nodes.len() == 1).then(|| nodes.pop())?
}

fn only_part(text: &str) -> Option<Node> {
    let tree = markdown::to_mdast(text, &markdown::ParseOptions::gfm()).ok()?;
    let Node::Root(root) = tree else { return None };
    let Node::Paragraph(paragraph) = only_one(root.children)? else {
        return None;
    };
    only_one(paragraph.children)
}

fn in_ticks(code: &str) -> (String, usize) {
    let ticks = "`".repeat(longest_run(code, '`') + 1);
    let touches = code.starts_with('`') || code.ends_with('`');
    let gap = if touches { " " } else { "" };
    let start = ticks.len() + gap.len();
    (format!("{ticks}{gap}{code}{gap}{ticks}"), start)
}

fn out_of_ticks(code: &str) -> Option<&str> {
    let Some(Node::InlineCode(_)) = only_part(code) else {
        return None;
    };
    let ticks = run_at_the_start(code, '`');
    let inside = code.get(ticks..code.len().checked_sub(ticks)?)?;
    let without_the_gap = inside
        .strip_prefix(' ')
        .and_then(|rest| rest.strip_suffix(' '))
        .filter(|rest| rest.starts_with('`') || rest.ends_with('`'));
    Some(without_the_gap.unwrap_or(inside))
}

fn is_an_address(text: &str) -> bool {
    let has_scheme = ["https://", "http://", "mailto:"].iter().any(|scheme| {
        let start = text.get(..scheme.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(scheme)) && text.len() > scheme.len()
    });
    has_scheme && !text.contains(char::is_whitespace)
}

struct Page<'a> {
    text: &'a str,
    selected: Range<usize>,
}

impl Page<'_> {
    fn line_break(&self) -> &'static str {
        let first = self.text.find('\n').unwrap_or_default();
        if self.text[..first].ends_with('\r') {
            "\r\n"
        } else {
            "\n"
        }
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |before| before + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        let end = self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |length| at + length);
        if end < self.text.len() && self.text[..end].ends_with('\r') {
            end - 1
        } else {
            end
        }
    }

    fn lines(&self) -> Range<usize> {
        let Range { start, end } = self.selected;
        let last = if start < end && self.text[..end].ends_with('\n') {
            end - 1
        } else {
            end
        };
        let first = self.line_start(start);
        first..self.line_end(last).max(first)
    }

    fn with_lines(&self, change: impl FnOnce(&[&str]) -> Vec<String>) -> Edit {
        let range = self.lines();
        let whole = &self.text[range.clone()];
        let raw: Vec<&str> = whole.split('\n').collect();
        let without_return = |line: &&'_ str| line.strip_suffix('\r').unwrap_or(line).len();
        let lengths: Vec<usize> = raw.iter().map(without_return).collect();
        let bodies: Vec<&str> = (raw.iter().zip(&lengths))
            .map(|(line, length)| &line[..*length])
            .collect();
        let changed: Vec<String> = change(&bodies)
            .into_iter()
            .zip(raw.iter().zip(&lengths))
            .map(|(line, (raw, length))| line + &raw[*length..])
            .collect();
        let text = changed.join("\n");
        let end = range.start + text.len();
        let selected = if self.selected.is_empty() {
            let from_the_end = range.end.saturating_sub(self.selected.start);
            let caret = end.saturating_sub(from_the_end).max(range.start);
            caret..caret
        } else {
            range.start..end
        };
        Edit {
            range,
            text,
            selected,
        }
    }

    fn unchanged(&self) -> Edit {
        Edit {
            range: self.selected.clone(),
            text: self.text[self.selected.clone()].to_owned(),
            selected: self.selected.clone(),
        }
    }

    fn sample(&self, before: &str, sample: &str, after: &str) -> Edit {
        if self.text[self.selected.clone()].contains('\n') {
            return self.unchanged();
        }
        let at = self.selected.start;
        let start = at + before.len();
        Edit {
            range: self.selected.clone(),
            text: format!("{before}{sample}{after}"),
            selected: start..start + sample.len(),
        }
    }

    fn pieces(&self) -> Vec<Range<usize>> {
        let mut pieces = Vec::new();
        let mut start = self.selected.start;
        for line in self.text[self.selected.clone()].split_inclusive('\n') {
            let mut range = start..start + line.len();
            start = range.end;
            let whole = self.line_start(range.start)..self.line_end(range.start).max(range.start);
            if range.start == whole.start {
                let mark = mark_before_the_words(&self.text[whole.clone()]);
                range.start = (range.start + mark).min(range.end);
            }
            let piece = trimmed(self.text, range);
            if !piece.is_empty() {
                pieces.push(piece);
            }
        }
        pieces
    }

    fn with_pieces(&self, pieces: &[Range<usize>], change: impl Fn(&str) -> String) -> Edit {
        let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
            return self.unchanged();
        };
        let range = first.start..last.end;
        let mut text = String::new();
        let mut copied = range.start;
        for piece in pieces {
            text.push_str(&self.text[copied..piece.start]);
            text.push_str(&change(&self.text[piece.clone()]));
            copied = piece.end;
        }
        let selected = range.start..range.start + text.len();
        Edit {
            range,
            text,
            selected,
        }
    }

    fn with_stars(&self, stars: Stars, sample: &str) -> Edit {
        let mark = "*".repeat(stars.count());
        let count = mark.len();
        let pieces = self.pieces();
        if pieces.is_empty() {
            return self.sample(&mark, sample, &mark);
        }
        if (pieces.iter()).all(|piece| stars.are_inside(&self.text[piece.clone()])) {
            return self.with_pieces(&pieces, |words| {
                words[count..words.len() - count].to_owned()
            });
        }
        let [piece] = pieces.as_slice() else {
            return self.with_pieces(&pieces, |words| {
                if stars.are_inside(words) {
                    words.to_owned()
                } else {
                    format!("{mark}{words}{mark}")
                }
            });
        };
        let around = run_at_the_end(&self.text[..piece.start], '*')
            .min(run_at_the_start(&self.text[piece.end..], '*'));
        let words = &self.text[piece.clone()];
        if stars.are_inside(&self.text[piece.start - around..piece.end + around]) {
            let outside = count.min(around);
            let inside = count - outside;
            let text = words[inside..words.len() - inside].to_owned();
            let range = piece.start - outside..piece.end + outside;
            let selected = range.start..range.start + text.len();
            return Edit {
                range,
                text,
                selected,
            };
        }
        let start = piece.start + count;
        Edit {
            range: piece.clone(),
            text: format!("{mark}{words}{mark}"),
            selected: start..start + words.len(),
        }
    }

    fn code_around(&self, piece: &Range<usize>) -> Option<Range<usize>> {
        ["", " "].into_iter().find_map(|gap| {
            let before = self.text[..piece.start].strip_suffix(gap)?;
            let after = self.text[piece.end..].strip_prefix(gap)?;
            let ticks = run_at_the_end(before, '`').min(run_at_the_start(after, '`'));
            let around = before.len() - ticks..self.text.len() - after.len() + ticks;
            let words = &self.text[piece.clone()];
            (out_of_ticks(&self.text[around.clone()]) == Some(words)).then_some(around)
        })
    }

    fn with_ticks(&self, sample: &str) -> Edit {
        let pieces = self.pieces();
        let is_undone = |piece: &Range<usize>| out_of_ticks(&self.text[piece.clone()]).is_some();
        if pieces.is_empty() {
            return self.sample("`", sample, "`");
        }
        if pieces.iter().all(is_undone) {
            return self.with_pieces(&pieces, |code| {
                out_of_ticks(code).unwrap_or(code).to_owned()
            });
        }
        let [piece] = pieces.as_slice() else {
            return self.with_pieces(&pieces, |code| match out_of_ticks(code) {
                Some(_) => code.to_owned(),
                None => in_ticks(code).0,
            });
        };
        let code = &self.text[piece.clone()];
        if let Some(range) = self.code_around(piece) {
            let selected = range.start..range.start + code.len();
            return Edit {
                range,
                text: code.to_owned(),
                selected,
            };
        }
        let (text, start) = in_ticks(code);
        let start = piece.start + start;
        Edit {
            range: piece.clone(),
            text,
            selected: start..start + code.len(),
        }
    }

    fn with_a_link(&self, sample: &str) -> Edit {
        let range = trimmed(self.text, self.selected.clone());
        let words = &self.text[range.clone()];
        if is_an_address(words) {
            let start = range.start + 1;
            return Edit {
                text: format!("[{sample}]({words})"),
                selected: start..start + sample.len(),
                range,
            };
        }
        let words = if words.is_empty() { sample } else { words };
        let start = range.start + words.len() + 3;
        Edit {
            text: format!("[{words}]({NEW_ADDRESS})"),
            selected: start..start + NEW_ADDRESS.len(),
            range,
        }
    }

    fn with_a_block(&self, block: &str, selected: Range<usize>) -> Edit {
        let line_break = self.line_break();
        let lines = self.lines();
        let is_here = self.selected.is_empty() && is_blank(&self.text[lines.clone()]);
        let (range, gaps) = if is_here {
            let before = self.text[..lines.start].trim_end_matches(['\n', '\r']);
            let previous = self.text[..lines.start].strip_suffix('\n');
            let touches = previous.is_some_and(|previous| {
                let start = previous.rfind('\n').map_or(0, |at| at + 1);
                !is_blank(&previous[start..])
            });
            (lines, usize::from(touches && !before.is_empty()))
        } else {
            (lines.end..lines.end, 2)
        };
        let after = self.text[range.end..].split_once('\n');
        let next = after.map(|(_, next)| next.split('\n').next().unwrap_or_default());
        let has_a_neighbour = next.is_some_and(|next| !is_blank(next));
        let before = line_break.repeat(gaps);
        let after = line_break.repeat(usize::from(has_a_neighbour));
        let start = range.start + before.len();
        Edit {
            range,
            text: format!("{before}{block}{after}"),
            selected: start + selected.start..start + selected.end,
        }
    }

    fn with_a_table(&self, samples: &Samples) -> Edit {
        let Samples { name, meaning, .. } = samples;
        let table = [
            format!("| {name} | {meaning} |"),
            "| --- | --- |".to_owned(),
            "|  |  |".to_owned(),
        ];
        let start = "| ".len();
        self.with_a_block(&table.join(self.line_break()), start..start + name.len())
    }

    fn with_a_code_block(&self) -> Edit {
        let line_break = self.line_break();
        if self.selected.is_empty() {
            let fence = "`".repeat(SHORTEST_FENCE);
            let caret = fence.len() + line_break.len();
            let block = format!("{fence}{line_break}{line_break}{fence}");
            return self.with_a_block(&block, caret..caret);
        }
        let range = self.lines();
        let code = &self.text[range.clone()];
        let fence = "`".repeat(SHORTEST_FENCE.max(longest_run(code, '`') + 1));
        let start = range.start + fence.len() + line_break.len();
        Edit {
            text: format!("{fence}{line_break}{code}{line_break}{fence}"),
            selected: start..start + code.len(),
            range,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MarkdownTool::{
        Bold, Bullets, Checklist, Code, CodeBlock, Heading, Italic, Link, Numbers, Quote, Table,
    };

    fn samples() -> Samples {
        Samples {
            text: "text".to_owned(),
            code: "code".to_owned(),
            name: "Name".to_owned(),
            meaning: "Meaning".to_owned(),
        }
    }

    fn read(marked: &str) -> (String, Range<usize>) {
        let start = marked.find('[').expect("the selection opens");
        let end = marked.rfind(']').expect("the selection closes") - 1;
        let text = format!(
            "{}{}{}",
            &marked[..start],
            &marked[start + 1..=end],
            &marked[end + 2..]
        );
        (text, start..end)
    }

    fn written(text: &str, selected: &Range<usize>) -> String {
        let (start, end) = (selected.start, selected.end);
        format!("{}[{}]{}", &text[..start], &text[start..end], &text[end..])
    }

    fn after(tool: MarkdownTool, marked: &str) -> String {
        let (mut text, selected) = read(marked);
        let edit = edit(tool, &text, selected, &samples());
        text.replace_range(edit.range, &edit.text);
        written(&text, &edit.selected)
    }

    fn check(tool: MarkdownTool, cases: &[(&str, &str)]) {
        for (before, wanted) in cases {
            assert_eq!(after(tool, before), *wanted, "{tool:?} on {before:?}");
        }
    }

    #[test]
    fn a_heading_goes_deeper_and_back_to_text() {
        check(
            Heading,
            &[
                ("ab[]c", "# ab[]c"),
                ("# ab[]c", "## ab[]c"),
                ("## ab[]c", "### ab[]c"),
                ("### ab[]c", "ab[]c"),
                ("##### abc[]", "abc[]"),
                ("#[]", "## []"),
                ("[]", "# []"),
                ("[]# a", "#[]# a"),
                ("#tag[]", "# #tag[]"),
                ("x\n[a\n\nb]\ny", "x\n[# a\n\n# b]\ny"),
                ("x\n[a\n]y", "x\n[# a]\ny"),
                ("[a\r\nb]\r\nc", "[# a\r\n# b]\r\nc"),
            ],
        );
    }

    #[test]
    fn bold_and_italic_go_on_and_off() {
        check(
            Bold,
            &[
                ("a []b", "a **[text]**b"),
                ("a **[text]**b", "a [text]b"),
                ("a [ word ]b", "a  **[word]** b"),
                ("[**word**]", "[word]"),
                ("*[word]*", "***[word]***"),
                ("***[word]***", "*[word]*"),
                ("[ที่นี่]", "**[ที่นี่]**"),
                ("[- a\n\n1. b]", "- [**a**\n\n1. **b**]"),
                ("[**a**\n**b**]", "[a\nb]"),
                ("[**a**\nb]", "[**a**\n**b**]"),
                ("[   ]", "**[text]**"),
                ("x *[*a*]* y", "x [a] y"),
                ("ก*[*a*]*", "ก[a]"),
                ("*[*a*]*", "[a]"),
            ],
        );
        check(
            Italic,
            &[
                ("[]", "*[text]*"),
                ("*[text]*", "[text]"),
                ("**[word]**", "***[word]***"),
                ("***[word]***", "**[word]**"),
                ("[# Title]", "# *[Title]*"),
                ("[> - quoted]", "> - *[quoted]*"),
            ],
        );
    }

    fn is_all_one(tool: MarkdownTool, marked: &str) -> bool {
        use markdown::mdast::Node;
        let (text, _) = read(marked);
        let tree = markdown::to_mdast(&text, &markdown::ParseOptions::gfm());
        let tree = tree.expect("it reads as Markdown");
        let Some([Node::Paragraph(paragraph)]) = tree.children().map(Vec::as_slice) else {
            return false;
        };
        matches!(
            (tool, paragraph.children.as_slice()),
            (Bold, [Node::Strong(_)])
                | (Italic, [Node::Emphasis(_)])
                | (Code, [Node::InlineCode(_)])
        )
    }

    #[test]
    fn a_pair_of_marks_counts_only_when_it_belongs_together() {
        for (tool, before, wanted) in [
            (Bold, "[**a** and **b**]", "**[**a** and **b**]**"),
            (Italic, "[*a* and *b*]", "*[*a* and *b*]*"),
            (Code, "[`a` and `b`]", "`` [`a` and `b`] ``"),
            (Italic, "[**a** and **b**]", "*[**a** and **b**]*"),
            (Bold, "[*a* and *b*]", "**[*a* and *b*]**"),
            (Bold, "**[a** and **b]**", "****[a** and **b]****"),
            (Code, "[`a]", "`` [`a] ``"),
        ] {
            let once = after(tool, before);
            assert_eq!(once, wanted, "{tool:?} on {before:?}");
            assert!(is_all_one(tool, &once), "{tool:?} gave {once:?}");
            assert_eq!(after(tool, &once), before, "{tool:?} twice on {before:?}");
        }
        check(
            Bold,
            &[
                ("[**a** and **b**\nc]", "[****a** and **b****\n**c**]"),
                ("[****a** and **b****\n**c**]", "[**a** and **b**\nc]"),
            ],
        );
    }

    #[test]
    fn marks_on_blank_lines_keep_the_line_breaks() {
        for tool in [Bold, Italic, Code] {
            for blank in ["a[\n\n]b", "[\n]", "a\r\n[\r\n]b", "a[  \n  ]b"] {
                assert_eq!(after(tool, blank), blank, "{tool:?} on {blank:?}");
            }
        }
    }

    #[test]
    fn code_uses_as_many_ticks_as_it_needs() {
        check(
            Code,
            &[
                ("[]", "`[code]`"),
                ("`[code]`", "[code]"),
                ("[`code`]", "[code]"),
                ("[a`b]", "``[a`b]``"),
                ("[`a]", "`` [`a] ``"),
                ("[a\nb]", "[`a`\n`b`]"),
            ],
        );
    }

    #[test]
    fn lists_change_into_each_other_and_back() {
        check(
            Bullets,
            &[
                ("a[]b", "- a[]b"),
                ("- a[]b", "a[]b"),
                ("[]", "- []"),
                ("[a\n\nb]", "[- a\n\n- b]"),
                ("[- a\n- b]", "[a\nb]"),
                ("[1. a\n- b]", "[- a\n- b]"),
                ("[- [x] a\n- [ ] b]", "[- a\n- b]"),
                ("  [a]", "[  - a]"),
                ("-[]", "- -[]"),
            ],
        );
        check(
            Numbers,
            &[
                ("[a\nb\n\nc]", "[1. a\n2. b\n\n3. c]"),
                ("[1. a\n2) b]", "[a\nb]"),
                ("[* a\n* b]", "[1. a\n2. b]"),
                ("2026[]", "1. 2026[]"),
            ],
        );
        check(
            Checklist,
            &[
                ("[a\n- b]", "[- [ ] a\n- [ ] b]"),
                ("[- [ ] a\n- [x] b]", "[a\nb]"),
            ],
        );
    }

    #[test]
    fn a_quote_holds_its_blank_lines() {
        check(
            Quote,
            &[
                ("a[]", "> a[]"),
                ("> a[]", "a[]"),
                ("[]", "> []"),
                ("[a\n\nb]", "[> a\n>\n> b]"),
                ("[> a\n>\n>b]", "[a\n\nb]"),
                ("[> a\nb]", "[> > a\n> b]"),
            ],
        );
    }

    #[test]
    fn a_link_waits_for_the_part_that_is_missing() {
        check(Link, &[("see []", "see [text]([https://])")]);
        let (text, selected) = ("see docs here", 4..8);
        let linked = edit(Link, text, selected, &samples());
        assert_eq!(linked.text, "[docs](https://)");
        assert_eq!(linked.selected, 11..19);
        let address = edit(Link, "https://a.test/b", 0..16, &samples());
        assert_eq!(address.text, "[text](https://a.test/b)");
        assert_eq!(address.selected, 1..5);
    }

    #[test]
    fn a_table_and_a_code_block_stand_alone_and_delete_nothing() {
        let table = "| [Name] | Meaning |\n| --- | --- |\n|  |  |";
        check(
            Table,
            &[
                ("[]", table),
                ("a[]", &format!("a\n\n{table}")),
                ("a\n[]", &format!("a\n\n{table}")),
                ("a\n\n[]\nb", &format!("a\n\n{table}\n\nb")),
                ("a [word] b\nc", &format!("a word b\n\n{table}\n\nc")),
                ("a[]\n\nc", &format!("a\n\n{table}\n\nc")),
            ],
        );
        check(
            CodeBlock,
            &[
                ("[]", "```\n[]\n```"),
                ("a[]", "a\n\n```\n[]\n```"),
                ("[a\nb]", "```\n[a\nb]\n```"),
                ("x[y]z", "```\n[xyz]\n```"),
                ("[```\na\n```]", "````\n[```\na\n```]\n````"),
                ("a\r\n[b]\r\n", "a\r\n```\r\n[b]\r\n```\r\n"),
            ],
        );
    }

    #[test]
    fn a_selection_that_ends_with_a_windows_line_break_leaves_no_stray_return() {
        let table = "| [Name] | Meaning |\r\n| --- | --- |\r\n|  |  |";
        check(
            Table,
            &[("[a\r\n]b", &format!("a\r\n\r\n{table}\r\n\r\nb"))],
        );
        check(CodeBlock, &[("[a\r\n]b", "```\r\n[a]\r\n```\r\nb")]);
        check(Heading, &[("[a\r\n]b", "[# a]\r\nb")]);
    }

    fn letters(text: &str) -> Vec<char> {
        let text = text.replace("[x]", "");
        text.chars().filter(|one| one.is_alphabetic()).collect()
    }

    fn are_in_order(wanted: &[char], within: &[char]) -> bool {
        let mut within = within.iter();
        wanted.iter().all(|one| within.any(|other| other == one))
    }

    fn marks_of(tool: MarkdownTool) -> &'static [char] {
        match tool {
            Bold | Italic => &['*'],
            Code => &['`', ' '],
            _ => &[],
        }
    }

    #[test]
    fn every_tool_works_at_every_place_of_a_text() {
        let text = "# หัว\r\n\r\n- [x] `ก`\n> *b* ก**ค**ง *d*\n\n```\n|a|\n```\r\n";
        let places: Vec<usize> = (0..=text.len())
            .filter(|at| text.is_char_boundary(*at))
            .collect();
        for tool in MarkdownTool::ALL {
            for (index, start) in places.iter().enumerate() {
                for end in &places[index..] {
                    let edit = edit(tool, text, *start..*end, &samples());
                    let mut changed = text.to_owned();
                    changed.replace_range(edit.range, &edit.text);
                    assert!(changed.get(edit.selected.clone()).is_some(), "{tool:?}");
                    let place = written(text, &(*start..*end));
                    assert!(
                        are_in_order(&letters(text), &letters(&changed)),
                        "{tool:?} on {place:?} gave {changed:?}"
                    );
                    let marks = marks_of(tool);
                    if !marks.is_empty() {
                        let before = text[..*start].trim_end_matches(marks);
                        let after = text[*end..].trim_start_matches(marks);
                        assert!(
                            changed.starts_with(before) && changed.ends_with(after),
                            "{tool:?} on {place:?} gave {changed:?}"
                        );
                    }
                }
            }
        }
    }
}
