pub(crate) mod desk;
pub mod model;
mod sent;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;
mod whole;

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, FocusHandle, FontWeight, KeyDownEvent, Role,
    ScrollStrategy, SharedString, UniformListScrollHandle, Window, div, px, uniform_list,
};
use pirap_components::{
    Button, Choice, Columns, Dropdown, Named as _, Notice, Segment, Segments, Track, code,
    focus_ring, heading, rich, words,
};
use pirap_domain::history::{ActorFilter, Change, ExportFormat, SettingName};
use pirap_domain::{
    Actor, BranchKey, DocPath, EntryId, Event, HistoryMenu, ImportKind, LoggedEntry, LoggedEvent,
    RedactedText, SecretSlot,
};
use pirap_icons::Icon;
use pirap_text::{Moment, Msg, digits, megabytes};
use pirap_themes::tokens;

use crate::screens::history::model::{HistoryModel, HistoryTrouble, Period, WhoFilter};
use crate::screens::history::sent::SentRequest;
use crate::screens::history::whole::Whole;
use crate::screens::request::DrawSvg;
use crate::screens::settings::model::SettingsPage;
use crate::screens::soon::soon;
use crate::shared::{Command, LeakOf, Menu, Outbox, document_name, leak_box};

const ROW: f32 = 40.;
const DETAIL_WIDTH: f32 = 312.;
const NARROW: f32 = 640.;
const COLUMNS: Columns<6> = Columns {
    tracks: [
        Track::Fixed(64.),
        Track::Share(60.),
        Track::Share(158.),
        Track::Share(92.),
        Track::Share(100.),
        Track::Share(84.),
    ],
    padding: 16.,
    gap: 10.,
};

type Entry = Arc<LoggedEntry<RedactedText>>;

pub struct HistoryScreen {
    pub model: HistoryModel,
    outbox: Outbox,
    selected: Option<EntryId>,
    list: FocusHandle,
    has_copied_command: bool,
    scroll: UniformListScrollHandle,
    whole: Option<Whole>,
    opening: Option<EntryId>,
    draw_svg: Option<DrawSvg>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mood {
    Plain,
    Written,
    Good,
    Bad,
}

struct Fact {
    label: Msg,
    value: SharedString,
    mood: Mood,
}

impl Fact {
    fn written(label: Msg, value: &RedactedText) -> Self {
        Self {
            label,
            value: value.to_string().into(),
            mood: Mood::Written,
        }
    }
}

struct Described {
    title: Msg,
    facts: Vec<Fact>,
    from: Option<SharedString>,
    to: Option<SharedString>,
    differences: Option<Msg>,
    changes: Vec<Change<RedactedText>>,
}

impl Described {
    fn plain(title: Msg) -> Self {
        Self {
            title,
            facts: Vec::new(),
            from: None,
            to: None,
            differences: None,
            changes: Vec::new(),
        }
    }

    fn moved(title: Msg, from: Option<SharedString>, to: Option<SharedString>) -> Self {
        Self {
            from,
            to,
            ..Self::plain(title)
        }
    }
}

pub(crate) fn branch_name(branch: &BranchKey, cx: &App) -> SharedString {
    match branch {
        BranchKey::Named(name) => name.to_string().into(),
        BranchKey::Detached(commit) => commit.short().to_owned().into(),
        BranchKey::NoGit => Msg::HistoryNoGit.text(cx),
    }
}

pub(crate) fn import_name(kind: &ImportKind) -> String {
    match kind {
        ImportKind::Dotenv => ".env".to_owned(),
        ImportKind::Envrc => ".envrc".to_owned(),
        ImportKind::Cargo => "Cargo".to_owned(),
        ImportKind::Compose => "Docker Compose".to_owned(),
        ImportKind::Json => "JSON".to_owned(),
        ImportKind::Yaml => "YAML".to_owned(),
        ImportKind::Postman => "Postman".to_owned(),
        ImportKind::Insomnia => "Insomnia".to_owned(),
        ImportKind::Bruno => "Bruno".to_owned(),
        ImportKind::Other(name) => name.clone(),
    }
}

fn slot_name(slot: &SecretSlot) -> String {
    slot.as_variable()
        .map_or_else(|| slot.to_string(), |name| name.to_string())
}

fn describe(event: &LoggedEvent<RedactedText>, cx: &App) -> Described {
    let text = |text: &Option<RedactedText>| text.as_ref().map(|text| text.to_string().into());
    let name = |document: &DocPath| document_name(document).to_string();
    let event = match event {
        LoggedEvent::Known(event) => event,
        LoggedEvent::Unknown { name, .. } => {
            return Described::plain(Msg::HistoryUnknownEvent {
                name: name.to_string(),
            });
        }
    };
    let not_recorded = || Some(Msg::HistoryNotRecorded.text(cx));
    match event {
        Event::RequestSent {
            document,
            environment,
            method,
            url,
            headers,
            body_bytes,
            millis,
            result,
            tests,
        } => SentRequest {
            document,
            environment: environment.as_ref(),
            method,
            url,
            headers,
            body_bytes: *body_bytes,
            millis: *millis,
            result,
            tests: *tests,
        }
        .described(cx),
        Event::EnvironmentSwitched {
            from,
            to,
            differences,
        } => Described {
            from: from.as_ref().map(document_name),
            to: to.as_ref().map(document_name),
            differences: Some(Msg::HistoryDifferences),
            changes: differences.clone(),
            ..Described::plain(Msg::HistoryEnvironmentSwitched)
        },
        Event::VariableChanged {
            name: variable,
            from,
            to,
            ..
        } => {
            let name = variable.to_string();
            let title = match (from, to) {
                (None, Some(_)) => Msg::HistoryVariableAdded { name },
                (Some(_), None) => Msg::HistoryVariableRemoved { name },
                (Some(_), Some(_)) | (None, None) => Msg::HistoryVariableChanged { name },
            };
            Described::moved(title, text(from), text(to))
        }
        Event::SecretViewed { slot, .. } => Described::moved(
            Msg::HistorySecretViewed {
                name: slot_name(slot),
            },
            None,
            not_recorded(),
        ),
        Event::SecretCopied { slot, .. } => Described::moved(
            Msg::HistorySecretCopied {
                name: slot_name(slot),
            },
            None,
            not_recorded(),
        ),
        Event::BranchSwitched { from, to } => Described::moved(
            Msg::HistoryBranchSwitched,
            Some(branch_name(from, cx)),
            Some(branch_name(to, cx)),
        ),
        Event::Imported {
            source,
            file,
            into,
            added,
            changed,
        } => {
            let outcome = if *changed == 0 {
                Msg::HistoryImportedNew {
                    count: digits(*added),
                    name: name(into),
                }
            } else {
                Msg::HistoryImportedBoth {
                    added: digits(*added),
                    changed: digits(*changed),
                    name: name(into),
                }
            };
            Described::moved(
                Msg::HistoryImported {
                    file: import_name(source),
                },
                Some(file.to_string().into()),
                Some(outcome.text(cx)),
            )
        }
        Event::Exported {
            document,
            format,
            with_secrets,
        } => {
            let format = match format {
                ExportFormat::Dotenv => Msg::ExportDotenv,
                ExportFormat::Json => Msg::ExportJson,
                ExportFormat::Postman => Msg::ExportPostman,
            }
            .text(cx)
            .to_string();
            let to = if *with_secrets {
                Msg::HistoryExportWithSecrets { format }
            } else {
                Msg::HistoryExportWithoutSecrets { format }
            };
            Described::moved(
                Msg::HistoryExported {
                    name: name(document),
                },
                None,
                Some(to.text(cx)),
            )
        }
        Event::Saved { document, changes } => Described {
            to: Some(
                Msg::HistorySavedChanges {
                    count: digits(changes.len() as u64),
                }
                .text(cx),
            ),
            differences: Some(Msg::HistoryChanges),
            changes: changes.clone(),
            ..Described::plain(Msg::HistorySaved {
                name: name(document),
            })
        },
        Event::Deleted { document } => Described::plain(Msg::HistoryDeleted {
            name: name(document),
        }),
        Event::DraftDiscarded { document } => Described::plain(Msg::HistoryDraftDiscarded {
            name: name(document),
        }),
        Event::SettingChanged { setting, from, to } => Described::moved(
            match setting {
                SettingName::HistoryDays => Msg::HistoryDaysChanged,
                SettingName::HistoryMegabytes => Msg::HistorySizeChanged,
            },
            Some(from.to_string().into()),
            Some(to.to_string().into()),
        ),
        Event::HistoryPruned {
            removed, remaining, ..
        } => {
            let entries = |count: u64| {
                Some(
                    Msg::CommonEntries {
                        count: digits(count),
                    }
                    .text(cx),
                )
            };
            Described::moved(Msg::HistoryPruned, entries(*removed), entries(*remaining))
        }
    }
}

impl HistoryScreen {
    pub fn new(outbox: Outbox, cx: &mut Context<Self>) -> Self {
        Self {
            model: HistoryModel::default(),
            outbox,
            selected: None,
            list: cx.focus_handle().tab_stop(true),
            has_copied_command: false,
            scroll: UniformListScrollHandle::new(),
            whole: None,
            opening: None,
            draw_svg: None,
        }
    }

    pub(crate) fn draw_svg_with(&mut self, draw_svg: DrawSvg) {
        self.draw_svg = Some(draw_svg);
    }

    #[cfg(feature = "perf")]
    pub fn list(&self) -> UniformListScrollHandle {
        self.scroll.clone()
    }

    pub fn set(&mut self, model: HistoryModel, cx: &mut Context<Self>) {
        if self.model.menu != model.menu {
            self.scroll = UniformListScrollHandle::new();
        }
        self.has_copied_command &= self.model.leak == model.leak;
        self.model = model;
        cx.notify();
    }

    fn shown(&self) -> Option<&Entry> {
        self.selected
            .and_then(|id| self.model.entries.iter().find(|entry| entry.stamp.id == id))
            .or_else(|| self.model.entries.first())
    }

    fn ask(
        &self,
        menu: HistoryMenu,
        period: Period,
        who: WhoFilter,
        branch: Option<BranchKey>,
        cx: &mut App,
    ) {
        self.outbox.send(
            Command::ShowHistory {
                menu,
                period,
                who,
                branch,
            },
            cx,
        );
    }

    fn periods(&self, cx: &App) -> Vec<Choice<Period>> {
        let now = Moment::new(self.model.now, cx);
        let week = Moment::new(now.start_of_day(6), cx);
        let kept = self
            .model
            .usage
            .map_or_else(Default::default, |usage| usage.limits)
            .days;
        vec![
            Choice::new(Period::Today, Msg::HistoryToday.text(cx), now.date(cx)),
            Choice::new(
                Period::LastWeek,
                Msg::HistoryWeek.text(cx),
                Msg::HistoryRange {
                    from: week.short_date(cx).to_string(),
                    to: now.short_date(cx).to_string(),
                }
                .text(cx),
            ),
            Choice::new(
                Period::Everything,
                Msg::HistoryAll {
                    count: digits(kept.get()),
                }
                .text(cx),
                Msg::HistoryAllAbout.text(cx),
            ),
        ]
    }

    fn branch_choices(&self, cx: &App) -> Vec<Choice<Option<BranchKey>>> {
        let mut choices = vec![Choice::new(
            None,
            Msg::HistoryAllBranches.text(cx),
            Msg::HistoryAllBranchesAbout.text(cx),
        )];
        let current = &self.model.current_branch;
        choices.push(Choice::new(
            Some(current.clone()),
            branch_name(current, cx),
            Msg::HistoryCurrentBranch.text(cx),
        ));
        choices.extend(
            self.model
                .branches
                .iter()
                .filter(|branch| *branch != current)
                .map(|branch| {
                    Choice::new(
                        Some(branch.clone()),
                        branch_name(branch, cx),
                        Msg::HistoryOtherBranch.text(cx),
                    )
                }),
        );
        choices
    }

    pub fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let model = &self.model;
        let everyone = vec![
            Choice::new(
                None,
                Msg::HistoryEveryone.text(cx),
                Msg::HistoryEveryoneAbout.text(cx),
            ),
            Choice::new(
                Some(ActorFilter::User),
                Msg::HistoryYouOnly.text(cx),
                Msg::HistoryYouAbout.text(cx),
            ),
            Choice::new(
                Some(ActorFilter::AnyMcp),
                Msg::RailMcp.text(cx),
                Msg::HistoryMcpAbout.text(cx),
            ),
            Choice::new(
                Some(ActorFilter::Git),
                Msg::HistoryGit.text(cx),
                Msg::HistoryGitAbout.text(cx),
            ),
        ];
        let (for_period, for_who, for_branch) = (cx.entity(), cx.entity(), cx.entity());
        div()
            .flex()
            .flex_col()
            .child(heading(Msg::HistoryPeriod.text(cx), true, cx))
            .child(Dropdown::new(
                "history-period",
                Msg::HistoryPeriod.text(cx),
                self.periods(cx),
                Some(&model.period),
                move |period, _, cx| {
                    for_period.update(cx, |screen, cx| {
                        let model = &screen.model;
                        let (who, branch) = (model.who.clone(), model.branch.clone());
                        screen.ask(model.menu, *period, who, branch, cx);
                    });
                },
            ))
            .child(heading(Msg::HistoryWho.text(cx), false, cx))
            .child(Dropdown::new(
                "history-who",
                Msg::HistoryWho.text(cx),
                everyone,
                Some(&model.who),
                move |who, _, cx| {
                    for_who.update(cx, |screen, cx| {
                        let model = &screen.model;
                        let branch = model.branch.clone();
                        screen.ask(model.menu, model.period, who.clone(), branch, cx);
                    });
                },
            ))
            .child(heading(Msg::HistoryBranch.text(cx), false, cx))
            .child(Dropdown::new(
                "history-branch",
                Msg::HistoryBranch.text(cx),
                self.branch_choices(cx),
                Some(&model.branch),
                move |branch, _, cx| {
                    for_branch.update(cx, |screen, cx| {
                        let model = &screen.model;
                        let who = model.who.clone();
                        screen.ask(model.menu, model.period, who, branch.clone(), cx);
                    });
                },
            ))
            .into_any_element()
    }

    fn tabs(&self, room: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let segments = HistoryMenu::ALL
            .into_iter()
            .map(|menu| {
                let (icon, name) = match Menu::of_history(menu) {
                    Some(menu) => (menu.icon(), menu.name()),
                    None => (Icon::Folder, Msg::HistoryWorkspace),
                };
                let count = self.model.counts.of(menu);
                let name = name.text(cx);
                let entries = Msg::CommonEntries {
                    count: digits(count as u64),
                }
                .text(cx);
                Segment {
                    value: menu,
                    icon,
                    spoken: format!("{name}, {entries}").into(),
                    name,
                    count,
                }
            })
            .collect();
        let screen = cx.entity();
        Segments::new(
            "history-tabs",
            Msg::HistoryTabs.text(cx),
            segments,
            self.model.menu,
            move |menu, _, cx| {
                screen.update(cx, |screen, cx| {
                    let model = &screen.model;
                    let (who, branch) = (model.who.clone(), model.branch.clone());
                    screen.ask(*menu, model.period, who, branch, cx);
                });
            },
        )
        .icons(room >= NARROW)
    }

    fn row(&self, index: usize, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let is_shown = self
            .shown()
            .is_some_and(|shown| shown.stamp.id == entry.stamp.id);
        let described = describe(&entry.event, cx);
        let who = HistoryModel::who_label(&entry.stamp.actor).text(cx);
        let none = Msg::CommonNone.text(cx);
        let clock = Moment::new(entry.stamp.at, cx).clock();
        let title = described.title.text(cx);
        let id = entry.stamp.id;
        let cells: [AnyElement; 6] = [
            code(clock.clone()).whitespace_nowrap().into_any_element(),
            words(who.clone()).truncate().into_any_element(),
            words(title.clone())
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
            code(described.from.unwrap_or_else(|| none.clone()))
                .truncate()
                .text_color(tokens.muted)
                .into_any_element(),
            code(described.to.unwrap_or(none))
                .truncate()
                .into_any_element(),
            words(branch_name(&entry.stamp.branch, cx))
                .truncate()
                .text_color(tokens.muted)
                .into_any_element(),
        ];
        COLUMNS
            .row()
            .id(("entry", index))
            .test_support()
            .role(Role::Row)
            .named(SharedString::from(format!("{clock}, {who}, {title}")))
            .aria_selected(is_shown)
            .h(px(ROW))
            .border_b_1()
            .border_color(tokens.line)
            .cursor_pointer()
            .when(is_shown, |row| row.bg(tokens.tint))
            .when(!is_shown, |row| row.hover(|style| style.bg(tokens.sunk)))
            .on_click(cx.listener(move |screen, _, _, cx| {
                screen.selected = Some(id);
                cx.notify();
            }))
            .children(
                cells
                    .into_iter()
                    .enumerate()
                    .map(|(column, cell)| COLUMNS.cell(column).child(cell)),
            )
            .into_any_element()
    }

    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.model.entries.len().saturating_sub(1);
        let shown = self.shown().map(|entry| entry.stamp.id);
        let now = self
            .model
            .entries
            .iter()
            .position(|entry| Some(entry.stamp.id) == shown)
            .unwrap_or(0);
        let next = match event.keystroke.key.as_str() {
            "down" => (now + 1).min(last),
            "up" => now.saturating_sub(1),
            "home" => 0,
            "end" => last,
            _ => return,
        };
        self.selected = self.model.entries.get(next).map(|entry| entry.stamp.id);
        self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    fn table(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (from, to) = match self.model.menu {
            HistoryMenu::Request => (Msg::HistoryResultFrom, Msg::HistoryTimeTo),
            HistoryMenu::Workspace
            | HistoryMenu::Flows
            | HistoryMenu::Nfts
            | HistoryMenu::LoadTest => (Msg::HistoryFrom, Msg::HistoryTo),
        };
        let header = COLUMNS.header(
            [
                Msg::HistoryTime,
                Msg::HistoryBy,
                Msg::HistoryEvent,
                from,
                to,
                Msg::HistoryBranch,
            ]
            .map(|label| label.text(cx)),
            36.,
            cx,
        );
        let screen = cx.entity();
        let total = self.model.entries.len();
        let list = uniform_list("entries", total, move |range: Range<usize>, _, cx| {
            screen.update(cx, |screen, cx| {
                if screen.model.has_more && range.end == total {
                    screen.outbox.send(Command::LoadMoreHistory, cx);
                }
                range
                    .map(|index| screen.row(index, &screen.model.entries[index].clone(), cx))
                    .collect::<Vec<_>>()
            })
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0();
        div()
            .id("history-table")
            .test_support()
            .role(Role::Table)
            .named(Msg::RailHistory.text(cx))
            .track_focus(&self.list)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(list)
            .children(focus_ring(&self.list, 0., -2., window, cx))
            .into_any_element()
    }

    fn detail(&self, entry: &Entry, cx: &Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let described = describe(&entry.event, cx);
        let at = Moment::new(entry.stamp.at, cx);
        let who = match &entry.stamp.actor {
            Actor::User => Msg::HistoryYouOnly,
            Actor::Mcp { .. } | Actor::Git | Actor::Pirap | Actor::Unknown => {
                HistoryModel::who_label(&entry.stamp.actor)
            }
        };
        let branch = branch_name(&entry.stamp.branch, cx);
        let branch = match &entry.stamp.commit {
            Some(commit) => rich(
                &Msg::HistoryAtCommit {
                    branch: branch.to_string(),
                    commit: commit.short().to_owned(),
                },
                cx,
            ),
            None => words(branch),
        };
        let fact = |label: Msg, value: AnyElement| {
            div()
                .flex()
                .gap(px(12.))
                .mb(px(8.))
                .child(
                    words(label.text(cx))
                        .w(px(100.))
                        .flex_none()
                        .text_color(tokens.muted),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        let subtitle = |text: Msg| {
            words(text.text(cx))
                .mb(px(8.))
                .font_weight(FontWeight::SEMIBOLD)
        };
        let facts: Vec<_> = described
            .facts
            .into_iter()
            .map(|shown| {
                let value = match shown.mood {
                    Mood::Written => code(shown.value),
                    Mood::Plain => words(shown.value),
                    Mood::Good => words(shown.value).text_color(tokens.green),
                    Mood::Bad => words(shown.value).text_color(tokens.red),
                };
                fact(shown.label, value.into_any_element())
            })
            .collect();
        let has_change = facts.is_empty() && (described.from.is_some() || described.to.is_some());
        let none = Msg::CommonNone.text(cx);
        let side = |text: SharedString, is_new: bool| {
            code(text)
                .flex_1()
                .min_w_0()
                .px(px(10.))
                .py(px(5.))
                .rounded(px(8.))
                .border_1()
                .border_color(if is_new { tokens.accent } else { tokens.line })
                .bg(tokens.sunk)
                .when(is_new, |side| {
                    side.text_color(tokens.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                })
        };
        let change = has_change.then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mb(px(14.))
                .child(side(
                    described.from.clone().unwrap_or_else(|| none.clone()),
                    false,
                ))
                .child(Icon::ChevronRight.sized(16.).text_color(tokens.ink))
                .child(side(described.to.clone().unwrap_or(none.clone()), true))
        });
        let differences = described
            .differences
            .filter(|_| !described.changes.is_empty())
            .map(|label| {
                div()
                    .mt(px(12.))
                    .child(subtitle(label))
                    .children(described.changes.iter().map(|change| {
                        let to = change
                            .to
                            .as_ref()
                            .map_or_else(|| none.clone(), |text| text.to_string().into());
                        div()
                            .flex()
                            .gap(px(12.))
                            .px(px(10.))
                            .py(px(9.))
                            .border_b_1()
                            .border_color(tokens.line)
                            .child(
                                code(change.field.to_string())
                                    .w(px(80.))
                                    .flex_none()
                                    .truncate(),
                            )
                            .child(code(to).flex_1().min_w_0())
                    }))
            });
        let whole = self.whole_buttons(entry, cx);
        div()
            .id("history-detail")
            .role(Role::Region)
            .named(Msg::HistoryDetails.text(cx))
            .flex_none()
            .w(px(DETAIL_WIDTH))
            .h_full()
            .overflow_y_scroll()
            .p(px(16.))
            .border_l_1()
            .border_color(tokens.line)
            .child(subtitle(described.title))
            .children(change)
            .children(facts)
            .child(fact(
                Msg::HistoryTime,
                words(format!("{} {}", at.date(cx), at.clock())).into_any_element(),
            ))
            .child(fact(Msg::HistoryBy, words(who.text(cx)).into_any_element()))
            .child(fact(Msg::HistoryBranch, branch.into_any_element()))
            .children(differences)
            .children(entry.cut_from.map(|bytes| {
                let about = Msg::HistoryCut {
                    size: megabytes(bytes),
                };
                words(about.text(cx)).mt(px(12.)).text_color(tokens.muted)
            }))
            .children(whole)
            .into_any_element()
    }

    fn trouble(
        &self,
        trouble: &HistoryTrouble,
        on_shrink: impl Fn(SettingsPage, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let again = Button::new("history-again", Msg::HistoryAgain.text(cx))
            .primary()
            .on_click(cx.listener(|screen, _, _, cx| {
                screen.outbox.send(Command::WriteHistoryAgain, cx);
            }));
        match trouble {
            HistoryTrouble::DiskFull(waiting) => Notice::new(
                Msg::HistoryDiskFull.text(cx),
                Msg::HistoryDiskFullAbout {
                    count: digits(waiting.entries as u64),
                    time: Moment::new(waiting.since, cx).hour_and_minute().to_string(),
                },
            )
            .also((waiting.dropped > 0).then(|| Msg::HistoryDropped {
                count: digits(waiting.dropped),
            }))
            .action(again)
            .action(
                Button::new("shrink-history", Msg::HistoryShrink.text(cx)).on_click(
                    move |_, window, cx| {
                        on_shrink(SettingsPage::History, window, cx);
                    },
                ),
            )
            .into_any_element(),
            HistoryTrouble::Unreadable => {
                Notice::new(Msg::HistoryUnreadable.text(cx), Msg::HistoryUnreadableAbout)
                    .action(again)
                    .into_any_element()
            }
        }
    }

    pub fn main(
        &mut self,
        room: f32,
        on_shrink: impl Fn(SettingsPage, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let whole = self.whole_window(window, cx);
        let tokens = tokens(cx);
        let model = &self.model;
        let has_none = model.entries.is_empty();
        let is_built = model.menu == HistoryMenu::Request;
        let later = Menu::of_history(model.menu).filter(|_| has_none && !is_built);
        let has_nothing_yet = has_none && !model.is_loading && !model.has_filters();
        let body = if let Some(trouble) = model.trouble.clone() {
            self.trouble(&trouble, on_shrink, cx)
        } else if let Some(menu) = later {
            soon(menu, cx)
        } else if model.is_empty_everywhere || has_nothing_yet {
            Notice::new(Msg::HistoryEmpty.text(cx), Msg::HistoryEmptyAbout).into_any_element()
        } else if model.entries.is_empty() && model.is_loading {
            div().flex_1().into_any_element()
        } else if let Some(entry) = self.shown().cloned() {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(self.table(window, cx))
                .child(self.detail(&entry, cx))
                .into_any_element()
        } else {
            let menu = model.menu;
            Notice::new(Msg::HistoryNone.text(cx), Msg::HistoryNoneAbout)
                .action(
                    Button::new("clear-filters", Msg::HistoryClear.text(cx))
                        .primary()
                        .on_click(cx.listener(move |screen, _, _, cx| {
                            screen.ask(menu, Period::Everything, None, None, cx);
                        })),
                )
                .into_any_element()
        };
        let leak = self.model.leak.clone().map(|leak| {
            let copy = cx.listener(|screen, command: &String, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
                screen.has_copied_command = true;
                cx.notify();
            });
            leak_box(
                &leak,
                LeakOf::History,
                self.has_copied_command,
                copy,
                None,
                cx,
            )
        });
        let usage = self.model.usage.map(|usage| {
            let used = megabytes(usage.bytes);
            Msg::HistoryUsed {
                count: digits(usage.limits.days.get()),
                limit: digits(usage.limits.megabytes.get()),
                used: used.trim_end_matches(" MB").to_owned(),
            }
            .text(cx)
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .px(px(16.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(tokens.line)
                    .child(self.tabs(room, cx)),
            )
            .children(leak)
            .child(body)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .px(px(16.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(tokens.line)
                    .text_size(px(12.))
                    .text_color(tokens.muted)
                    .child(div().children(usage.map(words)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(Icon::Lock.sized(16.).text_color(tokens.muted))
                            .child(words(Msg::HistoryReadOnly.text(cx))),
                    ),
            )
            .children(whole)
            .into_any_element()
    }
}
