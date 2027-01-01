use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui_kit::SharedString;
use icu_segmenter::LineSegmenter;

const WORD_END: char = '\u{200b}';

pub fn without_word_ends(text: &SharedString) -> SharedString {
    if text.contains(WORD_END) {
        text.replace(WORD_END, "").into()
    } else {
        text.clone()
    }
}

fn is_thai(letter: char) -> bool {
    matches!(letter, '\u{0e00}'..='\u{0e7f}')
}

fn thai_runs(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut end = 0;
    std::iter::from_fn(move || {
        let start = end + text[end..].find(is_thai)?;
        let length = text[start..].find(|letter| !is_thai(letter));
        end = length.map_or(text.len(), |length| start + length);
        Some(start..end)
    })
}

fn marked(run: &str) -> String {
    let words = LineSegmenter::new_lstm(Default::default());
    let mut marked = String::with_capacity(run.len() * 2);
    let mut start = 0;
    for end in words.segment_str(run).filter(|end| *end > 0) {
        if start > 0 {
            marked.push(WORD_END);
        }
        marked.push_str(&run[start..end]);
        start = end;
    }
    marked.push_str(&run[start..]);
    marked
}

#[derive(Debug, Default)]
pub struct WordEnds(HashMap<String, String>);

impl WordEnds {
    pub fn can_mark(text: &str) -> bool {
        text.contains(is_thai) && !text.contains(WORD_END)
    }

    pub fn unknown_runs(&self, text: &str) -> HashSet<String> {
        thai_runs(text)
            .map(|run| &text[run])
            .filter(|run| !self.0.contains_key(*run))
            .map(str::to_owned)
            .collect()
    }

    pub fn of_runs(runs: HashSet<String>) -> Self {
        let words = runs.into_iter().map(|run| {
            let marked = marked(&run);
            (run, marked)
        });
        Self(words.collect())
    }

    pub fn learn(&mut self, more: Self) {
        self.0.extend(more.0);
    }

    pub fn forget_all_but(&mut self, text: &str) {
        let used: HashSet<&str> = thai_runs(text).map(|run| &text[run]).collect();
        self.0.retain(|run, _| used.contains(run.as_str()));
    }

    pub fn mark(&self, text: &str) -> String {
        let mut marked = String::with_capacity(text.len() + text.len() / 4);
        let mut start = 0;
        for run in thai_runs(text) {
            marked.push_str(&text[start..run.start]);
            start = run.end;
            let run = &text[run];
            marked.push_str(self.0.get(run).map_or(run, String::as_str));
        }
        marked.push_str(&text[start..]);
        marked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ends(text: &str) -> String {
        let mut words = WordEnds::default();
        words.learn(WordEnds::of_runs(words.unknown_runs(text)));
        words.mark(text).replace(WORD_END, "|")
    }

    #[test]
    fn only_thai_words_get_an_end() {
        assert_eq!(
            ends("# สร้างคำสั่งซื้อ\n\n`GET /orders` **ไม่อย่างนั้น** ได้ 401\r\n"),
            "# สร้าง|คำ|สั่ง|ซื้อ\n\n`GET /orders` **ไม่|อย่าง|นั้น** ได้ 401\r\n"
        );
        assert_eq!(ends("แดชบอร์ดสรุปยอดขาย"), "แดชบอร์ด|สรุป|ยอด|ขาย");
        assert_eq!(ends("plain text"), "plain text");
        assert_eq!(ends(""), "");
    }

    #[test]
    fn the_text_comes_back_without_its_marks() {
        let text = "ผู้ใช้ต้องล็อกอินก่อน [ลิงก์](https://a.test/ไทยแลนด์) ๑๒๓ ฯลฯ";
        let mut words = WordEnds::default();
        words.learn(WordEnds::of_runs(words.unknown_runs(text)));
        let marked = SharedString::from(words.mark(text));
        assert!(marked.contains(WORD_END));
        assert_eq!(without_word_ends(&marked), text);
    }

    #[test]
    fn a_text_with_marks_of_its_own_is_left_alone() {
        assert!(WordEnds::can_mark("ไทย"));
        assert!(!WordEnds::can_mark("Thai"));
        assert!(!WordEnds::can_mark("ไทย\u{200b}แลนด์"));
    }

    #[test]
    fn a_run_is_learned_once_and_forgotten_when_it_is_gone() {
        let mut words = WordEnds::default();
        assert_eq!(words.unknown_runs("กา กา ขา").len(), 2);
        words.learn(WordEnds::of_runs(words.unknown_runs("กา กา ขา")));
        assert!(words.unknown_runs("ขา กา").is_empty());
        words.forget_all_but("ขา");
        assert_eq!(words.unknown_runs("ขา กา").len(), 1);
    }
}
