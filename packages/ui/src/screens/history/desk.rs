use std::num::NonZeroUsize;
use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_application::ports::{HistoryCursor, HistoryQuery, MenuCounts};
use pirap_application::session::{HistoryWaiting, SessionError, WorkspaceSession};
use pirap_domain::{BranchKey, HistoryFilter, HistoryMenu, LoggedEntry, RedactedText, Timestamp};
use pirap_text::Moment;

use crate::desk::Desk;
use crate::screens::history::model::{HistoryModel, HistoryTrouble, Period, Usage, WhoFilter};
use crate::screens::history::whole::Kept;
use crate::shared::{Leak, Menu};

const PAGE: NonZeroUsize = NonZeroUsize::new(200).expect("200 is not zero");
const LAST_WEEK: u16 = 6;

pub(crate) struct HistoryDesk {
    menu: HistoryMenu,
    period: Period,
    who: WhoFilter,
    branch: Option<BranchKey>,
    counts: MenuCounts,
    entries: Vec<Arc<LoggedEntry<RedactedText>>>,
    next: Option<HistoryCursor>,
    bytes: Option<u64>,
    waiting: Option<HistoryWaiting>,
    leak: Option<Leak>,
    is_unreadable: bool,
    is_empty_everywhere: bool,
    is_loading: bool,
    is_loaded: bool,
    asked: u64,
}

impl Default for HistoryDesk {
    fn default() -> Self {
        Self {
            menu: HistoryMenu::Workspace,
            period: Period::default(),
            who: None,
            branch: None,
            counts: MenuCounts::default(),
            entries: Vec::new(),
            next: None,
            bytes: None,
            waiting: None,
            leak: None,
            is_unreadable: false,
            is_empty_everywhere: false,
            is_loading: false,
            is_loaded: false,
            asked: 0,
        }
    }
}

struct Loaded {
    entries: Vec<Arc<LoggedEntry<RedactedText>>>,
    next: Option<HistoryCursor>,
    counts: MenuCounts,
    is_empty_everywhere: bool,
    bytes: u64,
}

fn load(session: &WorkspaceSession, query: &HistoryQuery) -> Result<Loaded, SessionError> {
    let page = session.history(query, "")?;
    let counts = session.history_counts(&query.filter, "")?;
    let is_empty_everywhere = page.newest_first.is_empty()
        && session
            .history_counts(&HistoryFilter::default(), "")?
            .total()
            == 0;
    Ok(Loaded {
        entries: page.newest_first.into_iter().map(Arc::new).collect(),
        next: page.next,
        counts,
        is_empty_everywhere,
        bytes: session.history_size_in_bytes()?,
    })
}

impl HistoryDesk {
    fn since(&self, now: Timestamp, cx: &gpui_kit::App) -> Option<Timestamp> {
        let now = Moment::new(now, cx);
        match self.period {
            Period::Today => Some(now.start_of_day(0)),
            Period::LastWeek => Some(now.start_of_day(LAST_WEEK)),
            Period::Everything => None,
        }
    }

    fn query(&self, now: Timestamp, cx: &gpui_kit::App) -> HistoryQuery {
        HistoryQuery {
            menu: self.menu,
            filter: HistoryFilter {
                since: self.since(now, cx),
                until: None,
                actor: self.who.clone(),
                branch: self.branch.clone(),
            },
            older_than: None,
            limit: PAGE,
        }
    }
}

impl Desk {
    pub(crate) fn show_history(
        &mut self,
        menu: HistoryMenu,
        period: Period,
        who: WhoFilter,
        branch: Option<BranchKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.history = HistoryDesk {
            menu,
            period,
            who,
            branch,
            counts: open.history.counts,
            bytes: open.history.bytes,
            waiting: open.history.waiting,
            leak: open.history.leak.take(),
            asked: open.history.asked,
            ..HistoryDesk::default()
        };
        self.load_history(window, cx);
    }

    pub(crate) fn load_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.backend.clock.now();
        let Some(open) = &mut self.open else {
            return;
        };
        open.history.asked += 1;
        open.history.is_loading = true;
        let asked = open.history.asked;
        let mut query = open.history.query(now, cx);
        let loaded = open.history.entries.len().max(PAGE.get());
        query.limit = NonZeroUsize::new(loaded).unwrap_or(PAGE);
        self.show_history_model(window, cx);
        self.in_background(
            window,
            cx,
            move |session| load(session, &query),
            move |desk, loaded, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                let history = &mut open.history;
                if history.asked != asked {
                    return;
                }
                history.is_loading = false;
                history.is_loaded = true;
                history.is_unreadable = loaded.is_err();
                match loaded {
                    Ok(loaded) => {
                        history.entries = loaded.entries;
                        history.next = loaded.next;
                        history.counts = loaded.counts;
                        history.is_empty_everywhere = loaded.is_empty_everywhere;
                        history.bytes = Some(loaded.bytes);
                    }
                    Err(_) => {
                        history.entries.clear();
                        history.next = None;
                    }
                }
                desk.show_history_model(window, cx);
            },
        );
    }

    pub(crate) fn load_more_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.backend.clock.now();
        let Some(open) = &mut self.open else {
            return;
        };
        let history = &mut open.history;
        let Some(next) = history.next.filter(|_| !history.is_loading) else {
            return;
        };
        history.is_loading = true;
        let asked = history.asked;
        let query = HistoryQuery {
            older_than: Some(next),
            ..history.query(now, cx)
        };
        self.in_background(
            window,
            cx,
            move |session| session.history(&query, ""),
            move |desk, page, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                let history = &mut open.history;
                if history.asked != asked {
                    return;
                }
                history.is_loading = false;
                match page {
                    Ok(page) => {
                        history
                            .entries
                            .extend(page.newest_first.into_iter().map(Arc::new));
                        history.next = page.next;
                    }
                    Err(_) => history.is_unreadable = true,
                }
                desk.show_history_model(window, cx);
            },
        );
    }

    pub(crate) fn load_history_bodies(
        &mut self,
        of: HistoryCursor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.history_bodies(of),
            move |desk, bodies, _, cx| {
                let kept = match bodies {
                    Ok(Some(bodies)) => Kept::Bodies(bodies),
                    Ok(None) => Kept::Nothing,
                    Err(_) => Kept::Unread,
                };
                let screen = desk.shell.read(cx).history.clone();
                screen.update(cx, |screen, cx| screen.bodies_came(of, kept, cx));
            },
        );
    }

    pub(crate) fn history_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.shell.read(cx).menu() {
            Menu::History => self.load_history(window, cx),
            Menu::Settings => self.measure_history(window, cx),
            Menu::Request
            | Menu::Flows
            | Menu::Nfts
            | Menu::LoadTest
            | Menu::Environment
            | Menu::Git
            | Menu::Mcp => {}
        }
    }

    pub(crate) fn history_waits(
        &mut self,
        waiting: Option<HistoryWaiting>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &mut self.open {
            open.history.waiting = waiting;
        }
        self.show_history_model(window, cx);
    }

    pub(crate) fn history_leaks(
        &mut self,
        leak: Option<Leak>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &mut self.open
            && open.history.leak != leak
        {
            open.history.leak = leak;
            self.show_history_model(window, cx);
        }
    }

    pub(crate) fn write_history_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.in_background(
            window,
            cx,
            |session| session.retry_history(),
            |desk, written, window, cx| {
                if let Err(error) = written {
                    desk.complain(&error, cx);
                }
                desk.load_history(window, cx);
            },
        );
    }

    pub(crate) fn follow_branch(
        &mut self,
        branch: BranchKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &mut self.open {
            open.branch = branch;
            open.environment.leave_the_branch();
            open.request.leave_the_branch();
        }
        self.show_history_model(window, cx);
    }

    pub(crate) fn show_history_model(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let now = self.backend.clock.now();
        let limits = self.settings().history;
        let Some(open) = &self.open else {
            return;
        };
        let history = &open.history;
        let trouble = match history.waiting {
            Some(waiting) => Some(HistoryTrouble::DiskFull(waiting)),
            None => history.is_unreadable.then_some(HistoryTrouble::Unreadable),
        };
        let model = HistoryModel {
            menu: history.menu,
            period: history.period,
            who: history.who.clone(),
            branch: history.branch.clone(),
            current_branch: open.branch.clone(),
            branches: open.branches.names(),
            counts: history.counts,
            entries: history.entries.clone(),
            has_more: history.next.is_some(),
            is_loading: history.is_loading || !history.is_loaded,
            is_empty_everywhere: history.is_empty_everywhere,
            trouble,
            leak: history.leak.clone(),
            usage: history.bytes.map(|bytes| Usage { bytes, limits }),
            now,
        };
        let screen = self.shell.read(cx).history.clone();
        screen.update(cx, |screen, cx| screen.set(model, cx));
    }
}
