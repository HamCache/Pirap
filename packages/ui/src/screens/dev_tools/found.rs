use std::sync::Arc;

use gpui_kit::base::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Task};
use pirap_application::session::{FoundRows, FoundUpTo, WorkspaceSession};

use super::DevTools;

pub(super) trait Filter: Copy + Default + PartialEq + Send + 'static {
    fn part(tools: &mut DevTools) -> &mut Found<Self>;
    fn show(tools: &mut DevTools, rows: FoundRows);
    fn find(self, session: &WorkspaceSession, search: &str, since: Option<FoundUpTo>) -> FoundRows;
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked<F> {
    filter: F,
    search: SharedString,
}

pub(super) struct Found<F> {
    pub(super) search: Entity<InputState>,
    pub(super) filter: F,
    pub(super) ids: Vec<u64>,
    pub(super) is_log_empty: bool,
    answers: Option<(Asked<F>, FoundUpTo)>,
    looking: Option<Task<()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    All,
    Ends {
        gone: usize,
        kept: usize,
        added: usize,
    },
}

impl<F: Filter> Found<F> {
    pub(super) fn new(search: Entity<InputState>) -> Self {
        Self {
            search,
            filter: F::default(),
            ids: Vec::new(),
            is_log_empty: true,
            answers: None,
            looking: None,
        }
    }

    pub(super) fn forget(&mut self) {
        self.ids.clear();
        self.is_log_empty = true;
        self.answers = None;
        self.looking = None;
    }

    pub(super) fn index_of(&self, id: u64) -> Option<usize> {
        self.ids.binary_search(&id).ok()
    }

    pub(super) fn take(&mut self, found: FoundRows) -> Change {
        self.is_log_empty = found.oldest.is_none();
        let first = if found.goes_on {
            found.oldest
        } else {
            found.ids.first().copied()
        };
        let gone = first.map_or(self.ids.len(), |first| {
            self.ids.partition_point(|id| *id < first)
        });
        let kept = &self.ids[gone..];
        let new = if found.goes_on {
            Some(found.ids.as_slice())
        } else {
            found.ids.strip_prefix(kept)
        };
        let Some(new) = new else {
            self.ids = found.ids;
            return Change::All;
        };
        let change = Change::Ends {
            gone,
            kept: kept.len(),
            added: new.len(),
        };
        self.ids.drain(..gone);
        self.ids.extend_from_slice(new);
        change
    }

    fn asked(&self, cx: &Context<DevTools>) -> Asked<F> {
        Asked {
            filter: self.filter,
            search: self.search.read(cx).value(),
        }
    }
}

impl DevTools {
    pub(super) fn look_for<F: Filter>(
        &mut self,
        session: &Arc<WorkspaceSession>,
        cx: &mut Context<Self>,
    ) -> bool {
        let part = F::part(self);
        let asked = part.asked(cx);
        let answered = part.answers.as_ref().filter(|(before, _)| *before == asked);
        let since = answered.map(|(_, up_to)| *up_to);
        if asked.search.is_empty() {
            part.looking = None;
            let found = asked.filter.find(session, "", since);
            self.show_found(asked, found);
            return true;
        }
        if part.looking.is_some() {
            return false;
        }
        let (session, wanted) = (session.clone(), asked.clone());
        let looking = cx.background_spawn(async move {
            let Asked { filter, search } = wanted;
            filter.find(&session, &search, since)
        });
        part.looking = Some(cx.spawn(async move |tools, cx| {
            let found = looking.await;
            let _ = tools.update(cx, |tools, cx| {
                let part = F::part(tools);
                part.looking = None;
                if part.asked(cx) == asked {
                    tools.show_found(asked, found);
                }
                cx.notify();
            });
        }));
        true
    }

    fn show_found<F: Filter>(&mut self, asked: Asked<F>, found: FoundRows) {
        F::part(self).answers = Some((asked, found.up_to));
        F::show(self, found);
    }
}
