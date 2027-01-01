use std::collections::HashSet;

use gpui_kit::prelude::*;
use gpui_kit::{Context, SharedString, Task};
use pirap_text::WordEnds;

const MARKED_AT_ONCE: usize = 600;

#[derive(Default)]
pub(super) struct Worded {
    asked: SharedString,
    shown: SharedString,
    is_marked: bool,
    words: WordEnds,
    work: Option<Task<()>>,
}

impl Worded {
    pub(super) fn is_marked(&self) -> bool {
        self.is_marked
    }

    pub(super) fn show(&mut self, text: &SharedString, cx: &mut Context<Self>) -> SharedString {
        if self.asked == *text {
            return self.shown.clone();
        }
        self.asked = text.clone();
        self.work = None;
        self.is_marked = WordEnds::can_mark(text);
        if !self.is_marked {
            self.shown = text.clone();
            return self.shown.clone();
        }
        let unknown = self.words.unknown_runs(text);
        let length: usize = unknown.iter().map(String::len).sum();
        if length <= MARKED_AT_ONCE {
            self.words.learn(WordEnds::of_runs(unknown));
            self.mark();
        } else {
            let is_one_long_edit = unknown.len() == 1 && !self.shown.is_empty();
            if !is_one_long_edit {
                self.shown = self.words.mark(text).into();
            }
            self.mark_later(unknown, cx);
        }
        self.shown.clone()
    }

    fn mark(&mut self) {
        self.words.forget_all_but(&self.asked);
        self.shown = self.words.mark(&self.asked).into();
    }

    fn mark_later(&mut self, unknown: HashSet<String>, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async move { WordEnds::of_runs(unknown) });
        self.work = Some(cx.spawn(async move |worded, cx| {
            let words = work.await;
            let _ = worded.update(cx, |worded, cx| {
                worded.words.learn(words);
                worded.mark();
                cx.notify();
            });
        }));
    }
}
