pub(crate) mod desk;
pub mod model;
#[cfg(any(feature = "dev", debug_assertions))]
pub mod states;

use std::num::NonZeroU32;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, Role, SharedString, Subscription, Window,
    div, img, px, relative,
};
use pirap_components::{
    Button, ButtonKind, Choice, Dropdown, Field, Modal, ModalFocus, ModalKind, Named as _, SideRow,
    Tone, banner, code, heading, problem, rich, words,
};
use pirap_domain::{HistoryLimits, SidebarWidth, Theme};
use pirap_icons::{Icon, app_picture};
use pirap_text::{LANGUAGES, Msg, digits, megabytes};
use pirap_themes::{Tokens, tokens};

use crate::screens::settings::model::{
    BrokenSettings, Clearing, LimitChange, SettingsModel, SettingsPage, Stored,
};
use crate::shared::{Command, Menu, Outbox, home_path};

const LINE_BUTTON_WIDTH: f32 = 140.;
const DAYS: Range = Range {
    min: HistoryLimits::DAYS.start().get(),
    max: HistoryLimits::DAYS.end().get(),
};
const MEGABYTES: Range = Range {
    min: HistoryLimits::MEGABYTES.start().get(),
    max: HistoryLimits::MEGABYTES.end().get(),
};
const BYTES_IN_A_MEGABYTE: u64 = 1_000_000;

#[derive(Clone, Copy)]
struct Range {
    min: u32,
    max: u32,
}

impl Range {
    fn read(self, typed: &str) -> Option<NonZeroU32> {
        let number: u32 = typed.trim().replace(',', "").parse().ok()?;
        (self.min..=self.max)
            .contains(&number)
            .then(|| NonZeroU32::new(number))
            .flatten()
    }

    fn problem(self) -> Msg {
        Msg::SettingsEnter {
            min: digits(self.min),
            max: digits(self.max),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    Clear(Clearing, Stored),
    Lower(LimitChange),
}

pub struct SettingsScreen {
    pub model: SettingsModel,
    page: SettingsPage,
    outbox: Outbox,
    days: Entity<InputState>,
    size: Entity<InputState>,
    question: Option<(ModalFocus, Question)>,
    _typing: [Subscription; 2],
}

impl SettingsScreen {
    pub fn new(outbox: Outbox, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let limits = HistoryLimits::default();
        let input = |number: NonZeroU32, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).default_value(number.to_string()))
        };
        let days = input(limits.days, window, cx);
        let size = input(limits.megabytes, window, cx);
        let on_event = |screen: &mut Self,
                        _: Entity<InputState>,
                        event: &InputEvent,
                        cx: &mut Context<Self>| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } | InputEvent::Blur => screen.apply_limits(cx),
            InputEvent::Focus => {}
        };
        let typing = [cx.subscribe(&days, on_event), cx.subscribe(&size, on_event)];
        Self {
            model: SettingsModel::default(),
            page: SettingsPage::default(),
            outbox,
            days,
            size,
            question: None,
            _typing: typing,
        }
    }

    pub fn set(&mut self, model: SettingsModel, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = |model: &SettingsModel| model.lower.map_or(model.limits, |lower| lower.limits);
        let has_moved = self.model.workspace != model.workspace;
        if has_moved {
            self.leave_question(window, cx);
        }
        if has_moved || wanted(&self.model) != wanted(&model) {
            let limits = wanted(&model);
            for (input, number) in [(&self.days, limits.days), (&self.size, limits.megabytes)] {
                let number = number.to_string();
                if input.read(cx).value() != number.as_str() {
                    input.update(cx, |input, cx| input.set_value(number, window, cx));
                }
            }
        }
        self.model = model;
        cx.notify();
    }

    pub fn has_modal(&self) -> bool {
        self.question.is_some()
    }

    pub fn page(&self) -> SettingsPage {
        self.page
    }

    pub fn show(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.page = page;
        if page == SettingsPage::History {
            self.outbox
                .send(Command::MeasureClearing(self.model.clearing), cx);
        }
        cx.notify();
    }

    fn apply_limits(&mut self, cx: &mut Context<Self>) {
        let days = DAYS.read(&self.days.read(cx).value());
        let megabytes = MEGABYTES.read(&self.size.read(cx).value());
        let (Some(days), Some(megabytes)) = (days, megabytes) else {
            return;
        };
        let limits = HistoryLimits { days, megabytes };
        let pending = self.model.lower.map(|lower| lower.limits);
        if limits == self.model.limits && pending.is_some() {
            self.outbox.send(Command::KeepLimits, cx);
        } else if limits != self.model.limits && Some(limits) != pending {
            self.outbox.send(Command::ChangeLimits(limits), cx);
        }
    }

    fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        self.question = Some((ModalFocus::open(window, cx), question));
        cx.notify();
    }

    pub fn ask_to_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(clears) = self.model.clears {
            self.ask(Question::Clear(self.model.clearing, clears), window, cx);
        }
    }

    fn leave_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((focus, _)) = self.question.take() {
            focus.close(window, cx);
        }
        cx.notify();
    }

    pub fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let row = |page: SettingsPage, icon: Icon, name: Msg, cx: &mut Context<Self>| {
            SideRow::new(
                ("settings-page", page as usize),
                name.text(cx),
                self.page == page,
                cx.listener(move |screen, _, _, cx| screen.show(page, cx)),
            )
            .icon(icon)
        };
        let general = row(SettingsPage::General, Icon::Panel, Msg::SettingsGeneral, cx);
        let history = row(
            SettingsPage::History,
            Icon::History,
            Msg::SettingsHistory,
            cx,
        );
        div()
            .flex()
            .flex_col()
            .child(heading(Msg::SettingsApp.text(cx), true, cx))
            .child(general)
            .child(heading(Msg::SettingsData.text(cx), false, cx))
            .child(history)
            .into_any_element()
    }

    fn header(&self, title: Msg, about: Msg, cx: &App) -> AnyElement {
        let tokens = tokens(cx);
        let state = if self.model.save_failed {
            Some((Icon::Warning, Msg::SettingsSaveFailed, tokens.red))
        } else if self.model.is_saved {
            Some((Icon::Check, Msg::SettingsSaved, tokens.green))
        } else {
            None
        };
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
                words(title.text(cx))
                    .flex_none()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(words(about.text(cx)).truncate().text_color(tokens.muted))
            .child(div().flex_1())
            .children(state.map(|(icon, message, ink)| {
                div()
                    .id("settings-state")
                    .role(Role::Status)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .text_color(ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon.sized(16.).text_color(ink))
                    .child(words(message.text(cx)))
            }))
            .into_any_element()
    }

    fn general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tokens = tokens(cx);
        let broken = self.model.broken.map(|broken| self.broken(broken, cx));
        let outbox = self.outbox.clone();
        let languages = LANGUAGES
            .iter()
            .map(|language| Choice::new(language.to_code(), language.name, language.described))
            .collect();
        let language = Dropdown::new(
            "settings-language",
            Msg::SettingsLanguage.text(cx),
            languages,
            Some(&self.model.language),
            move |code, _, cx| outbox.send(Command::SwitchLanguage(code.clone()), cx),
        );
        let outbox = self.outbox.clone();
        let themes = [
            (Theme::System, Msg::SettingsSystem, Msg::SettingsSystemAbout),
            (Theme::Light, Msg::SettingsLight, Msg::SettingsLightAbout),
            (Theme::Dark, Msg::SettingsDark, Msg::SettingsDarkAbout),
        ]
        .into_iter()
        .map(|(theme, title, about)| Choice::new(theme, title.text(cx), about.text(cx)))
        .collect();
        let theme = Dropdown::new(
            "settings-theme",
            Msg::SettingsTheme.text(cx),
            themes,
            Some(&self.model.theme),
            move |theme, _, cx| outbox.send(Command::SwitchTheme(*theme), cx),
        );
        let width = self.model.sidebar_width;
        let reset = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .child(words(format!("{} px", width.pixels())).text_color(tokens.muted))
            .child(
                Button::new("reset-sidebar", Msg::SettingsReset.text(cx))
                    .w(px(LINE_BUTTON_WIDTH))
                    .disabled(width == SidebarWidth::DEFAULT)
                    .on_click(cx.listener(|screen, _, _, cx| {
                        screen
                            .outbox
                            .send(Command::ResizeSidebar(SidebarWidth::DEFAULT), cx);
                    })),
            );
        let look = card(tokens)
            .child(line(
                Msg::SettingsLanguage,
                words(Msg::SettingsLanguageAbout.text(cx)),
                picker(language),
                true,
                cx,
            ))
            .child(line(
                Msg::SettingsTheme,
                words(Msg::SettingsThemeAbout.text(cx)),
                picker(theme),
                false,
                cx,
            ))
            .child(line(
                Msg::SettingsSidebar,
                words(Msg::SettingsSidebarAbout.text(cx)),
                reset,
                false,
                cx,
            ));
        let licences = self.model.licences.clone();
        let (file, shown_file) = (self.model.file.clone(), home_path(&self.model.file));
        let about = card(tokens)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(58.))
                    .px(px(16.))
                    .py(px(9.))
                    .child(img(app_picture()).size(px(40.)).flex_none())
                    .child(
                        div()
                            .child(
                                words(Msg::AppName.text(cx))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                rich(
                                    &Msg::SettingsVersion {
                                        version: self.model.version.to_string(),
                                    },
                                    cx,
                                )
                                .text_size(px(12.))
                                .text_color(tokens.muted),
                            ),
                    ),
            )
            .child(line(
                Msg::SettingsLicence,
                words(
                    if licences.is_some() {
                        Msg::SettingsLicenceAbout
                    } else {
                        Msg::SettingsLicenceDev
                    }
                    .text(cx),
                ),
                Button::new("licences", Msg::SettingsViewLicences.text(cx))
                    .w(px(LINE_BUTTON_WIDTH))
                    .disabled(licences.is_none())
                    .on_click(move |_, _, cx| {
                        if let Some(licences) = &licences {
                            cx.open_with_system(licences);
                        }
                    }),
                false,
                cx,
            ))
            .child(line(
                Msg::SettingsFile,
                code(shown_file).truncate(),
                Button::new("show-settings", Msg::CommonShowInFinder.text(cx))
                    .w(px(LINE_BUTTON_WIDTH))
                    .on_click(move |_, _, cx| cx.reveal_path(&file)),
                false,
                cx,
            ));
        broken
            .into_iter()
            .chain([
                section(Msg::SettingsAppearance.text(cx), true).into_any_element(),
                look.into_any_element(),
                section(Msg::SettingsAbout.text(cx), false).into_any_element(),
                about.into_any_element(),
            ])
            .collect()
    }

    fn broken(&self, broken: BrokenSettings, cx: &mut Context<Self>) -> AnyElement {
        let about = match broken {
            BrokenSettings::Invalid { line: Some(line) } => Msg::SettingsBrokenLine {
                line: line.to_string(),
            },
            BrokenSettings::Invalid { line: None } => Msg::SettingsBrokenFile,
            BrokenSettings::NewerFormat(format) => Msg::SettingsBrokenNewer {
                format: format.get().to_string(),
            },
            BrokenSettings::NoPermission => Msg::SettingsBrokenAccess,
        };
        let until = match broken {
            BrokenSettings::NewerFormat(_) => Msg::SettingsBrokenNewerUntil,
            BrokenSettings::Invalid { .. } | BrokenSettings::NoPermission => {
                Msg::SettingsBrokenUntil
            }
        };
        let until = words(until.text(cx))
            .mt(px(10.))
            .mb(px(12.))
            .into_any_element();
        let file = self.model.file.clone();
        let actions = div()
            .flex()
            .gap(px(8.))
            .child(
                Button::new("show-broken", Msg::CommonShowInFinder.text(cx))
                    .on_click(move |_, _, cx| cx.reveal_path(&file)),
            )
            .child(
                Button::new("read-settings", Msg::SettingsReadAgain.text(cx)).on_click(
                    cx.listener(|screen, _, _, cx| {
                        screen.outbox.send(Command::ReadSettingsAgain, cx);
                    }),
                ),
            )
            .into_any_element();
        problem(
            "settings-problem",
            Msg::SettingsBroken.text(cx),
            rich(&about, cx),
            vec![until, actions],
            cx,
        )
        .mb(px(20.))
        .into_any_element()
    }

    fn meter(&self, cx: &App) -> Option<AnyElement> {
        let stored = self.model.stored?;
        let tokens = tokens(cx);
        let limits = self
            .model
            .lower
            .map_or(self.model.limits, |lower| lower.limits);
        let limit = limits.max_bytes();
        let over = stored.bytes.saturating_sub(limit);
        let is_over = over > 0;
        let limit_name = format!("{} MB", digits(limits.megabytes.get()));
        let (note, ink) = if is_over {
            (
                Msg::SettingsOver {
                    size: megabytes(over),
                },
                tokens.amber,
            )
        } else {
            (Msg::SettingsOf { limit: limit_name }, tokens.muted)
        };
        let share = if is_over {
            1.
        } else {
            (stored.bytes as f64 / limit as f64) as f32
        };
        let mark = is_over.then(|| {
            div()
                .absolute()
                .top(px(-4.))
                .bottom(px(-4.))
                .left(relative((limit as f64 / stored.bytes as f64) as f32))
                .w(px(7.))
                .ml(px(-3.5))
                .rounded(px(2.))
                .border_2()
                .border_color(tokens.sunk)
                .bg(tokens.ink)
        });
        let bar = div()
            .id("history-space")
            .role(Role::Meter)
            .named(Msg::SettingsSpaceUsed.text(cx))
            .aria_numeric_value((stored.bytes / BYTES_IN_A_MEGABYTE) as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(limits.megabytes.get().into())
            .relative()
            .h(px(8.))
            .mt(px(8.))
            .mb(px(9.))
            .rounded_full()
            .bg(tokens.meter)
            .child(
                div()
                    .h_full()
                    .w(relative(share))
                    .rounded_full()
                    .bg(if is_over { tokens.amber } else { tokens.accent }),
            )
            .children(mark);
        Some(
            card(tokens)
                .px(px(16.))
                .py(px(12.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .child(
                            words(megabytes(stored.bytes))
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD),
                        )
                        .child(
                            words(note.text(cx))
                                .text_color(ink)
                                .when(is_over, |note| note.font_weight(FontWeight::SEMIBOLD)),
                        )
                        .child(div().flex_1())
                        .child(
                            words(
                                Msg::CommonEntries {
                                    count: digits(stored.entries),
                                }
                                .text(cx),
                            )
                            .text_color(tokens.muted),
                        ),
                )
                .child(bar)
                .child(rich(&Msg::SettingsStored, cx).text_color(tokens.muted))
                .into_any_element(),
        )
    }

    fn limit_line(
        &self,
        id: &'static str,
        (title, about, unit): (Msg, Msg, SharedString),
        (input, range): (&Entity<InputState>, Range),
        is_first: bool,
        cx: &App,
    ) -> AnyElement {
        let tokens = tokens(cx);
        let is_wrong = range.read(&input.read(cx).value()).is_none();
        let about = if is_wrong {
            div()
                .id((id, 1_usize))
                .role(Role::Alert)
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(tokens.red)
                .child(Icon::Warning.sized(14.).text_color(tokens.red))
                .child(words(range.problem().text(cx)))
                .into_any_element()
        } else {
            words(about.text(cx)).into_any_element()
        };
        let label = SharedString::from(format!("{}, {unit}", title.text(cx)));
        let control = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .child(
                Field::new(id, label, input)
                    .number()
                    .wrong(is_wrong)
                    .w(px(88.))
                    .min_h(px(36.))
                    .rounded(px(9.)),
            )
            .child(words(unit).min_w(px(32.)).text_color(tokens.muted));
        line(title, about, control, is_first, cx).into_any_element()
    }

    fn lower_line(&self, lower: LimitChange, cx: &mut Context<Self>) -> AnyElement {
        let (before, after) = limit_names(self.model.limits, lower.limits, cx);
        let is_new = lower.limits != self.model.limits;
        let (count, limit) = (digits(lower.removes.entries), after.clone());
        let (title, about) = if is_new {
            (Msg::SettingsBelow, Msg::SettingsBelowAbout { count, limit })
        } else {
            (
                Msg::SettingsOverNow,
                Msg::SettingsOverNowAbout { count, limit },
            )
        };
        let go_back = is_new.then(|| {
            Button::new("keep-limit", Msg::SettingsGoBack { limit: before }.text(cx)).on_click(
                cx.listener(|screen, _, _, cx| screen.outbox.send(Command::KeepLimits, cx)),
            )
        });
        let use_new = Button::new("use-limit", Msg::SettingsUseNew { limit: after }.text(cx))
            .kind(ButtonKind::Danger)
            .on_click(cx.listener(move |screen, _, window, cx| {
                screen.ask(Question::Lower(lower), window, cx);
            }));
        let actions = div()
            .flex()
            .flex_none()
            .gap(px(12.))
            .children(go_back)
            .child(use_new);
        limit_notice("lower-limit", &title, &about, actions, cx)
    }

    fn answer_line(&self, cx: &mut Context<Self>) -> AnyElement {
        let limits = self.model.limits;
        let (_, limit) = limit_names(limits, limits, cx);
        let keep = Button::new("keep-limits", Msg::SettingsKeep { limit }.text(cx)).on_click(
            cx.listener(move |screen, _, _, cx| {
                screen.outbox.send(Command::ChangeLimits(limits), cx);
            }),
        );
        let (title, about) = (Msg::SettingsStopped, Msg::SettingsStoppedAbout);
        limit_notice("answer-limits", &title, &about, keep, cx)
    }

    fn history(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let tokens = tokens(cx);
        let mut parts = Vec::new();
        match (&self.model.workspace, self.meter(cx)) {
            (Some(name), meter) => {
                let title = Msg::SettingsSpace {
                    name: name.to_string(),
                };
                parts.push(section(title.text(cx), true).into_any_element());
                parts.extend(if self.model.is_unread {
                    Some(self.unread(cx))
                } else {
                    meter
                });
            }
            (None, _) => parts.push(
                words(Msg::SettingsNoWorkspace.text(cx))
                    .text_color(tokens.muted)
                    .into_any_element(),
            ),
        }
        let notice = match self.model.lower {
            Some(lower) => Some(self.lower_line(lower, cx)),
            None if self.model.limits_need_an_answer => Some(self.answer_line(cx)),
            None => None,
        };
        parts.push(section(Msg::SettingsLimits.text(cx), false).into_any_element());
        parts.push(
            words(Msg::SettingsLimitsAbout.text(cx))
                .mt(px(-4.))
                .mb(px(8.))
                .text_color(tokens.muted)
                .into_any_element(),
        );
        parts.push(
            card(tokens)
                .child(self.limit_line(
                    "history-days",
                    (
                        Msg::SettingsDays,
                        Msg::SettingsDaysAbout,
                        Msg::SettingsDaysUnit.text(cx),
                    ),
                    (&self.days, DAYS),
                    true,
                    cx,
                ))
                .child(self.limit_line(
                    "history-size",
                    (Msg::SettingsSize, Msg::SettingsSizeAbout, "MB".into()),
                    (&self.size, MEGABYTES),
                    false,
                    cx,
                ))
                .children(notice)
                .into_any_element(),
        );
        if self.model.workspace.is_some() && !self.model.is_unread {
            parts.push(section(Msg::SettingsDeleteNow.text(cx), false).into_any_element());
            parts.push(self.clearing(cx));
        }
        parts
    }

    fn unread(&self, cx: &mut Context<Self>) -> AnyElement {
        let again = Button::new("measure-again", Msg::HistoryAgain.text(cx)).on_click(cx.listener(
            |screen, _, _, cx| {
                screen.outbox.send(Command::OpenedMenu(Menu::Settings), cx);
                screen.show(SettingsPage::History, cx);
            },
        ));
        problem(
            "history-unread",
            Msg::HistoryUnreadable.text(cx),
            rich(&Msg::HistoryUnreadableAbout, cx),
            vec![div().flex().mt(px(9.)).child(again).into_any_element()],
            cx,
        )
        .into_any_element()
    }

    fn clearing(&self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = tokens(cx);
        let days = |days: u32| {
            Choice::new(
                Clearing::OlderThanDays(days),
                Msg::CommonDays {
                    count: digits(days),
                }
                .text(cx),
                "",
            )
        };
        let choices = vec![
            days(7),
            days(30),
            days(60),
            Choice::new(
                Clearing::Everything,
                Msg::SettingsEverything.text(cx),
                Msg::SettingsEverythingAbout.text(cx),
            ),
        ];
        let outbox = self.outbox.clone();
        let clears = self.model.clears;
        let clearing = self.model.clearing;
        let about = match clears {
            Some(clears) => Msg::SettingsDeletes {
                count: digits(clears.entries),
                size: megabytes(clears.bytes),
            },
            None => Msg::SettingsOlderThanAbout,
        };
        let control = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .child(picker(Dropdown::new(
                "clearing",
                Msg::SettingsOlderThan.text(cx),
                choices,
                Some(&clearing),
                move |clearing, _, cx| outbox.send(Command::MeasureClearing(*clearing), cx),
            )))
            .child(
                Button::new("clear-history", Msg::SettingsDelete.text(cx))
                    .kind(ButtonKind::Danger)
                    .disabled(clears.is_none_or(|clears| clears.entries == 0))
                    .on_click(cx.listener(|screen, _, window, cx| screen.ask_to_clear(window, cx))),
            );
        card(tokens)
            .child(line(
                Msg::SettingsOlderThan,
                words(about.text(cx)),
                control,
                true,
                cx,
            ))
            .into_any_element()
    }

    fn question_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (focus, question) = self.question.as_ref()?;
        let question = *question;
        let tokens = tokens(cx);
        let stored = self.model.stored.unwrap_or_default();
        let (title, removes) = match question {
            Question::Clear(Clearing::OlderThanDays(days), removes) => (
                Msg::SettingsAskOlder {
                    count: digits(days),
                },
                removes,
            ),
            Question::Clear(Clearing::Everything, removes) => (Msg::SettingsAskAll, removes),
            Question::Lower(lower) => {
                let (_, limit) = limit_names(self.model.limits, lower.limits, cx);
                let title = if lower.limits == self.model.limits {
                    Msg::SettingsAskKeep { limit }
                } else {
                    Msg::SettingsAskLower { limit }
                };
                (title, lower.removes)
            }
        };
        let amount = |stored: Stored| Msg::SettingsAskAmount {
            count: digits(stored.entries),
            size: megabytes(stored.bytes),
        };
        let left = Stored {
            entries: stored.entries.saturating_sub(removes.entries),
            bytes: stored.bytes.saturating_sub(removes.bytes),
        };
        let mut facts = vec![
            (Msg::SettingsAskDelete, amount(removes)),
            (Msg::SettingsAskLeft, amount(left)),
        ];
        if let Some(name) = &self.model.workspace {
            facts.push((
                Msg::SettingsAskWorkspace,
                Msg::SettingsAskEveryBranch {
                    name: name.to_string(),
                },
            ));
        }
        if matches!(question, Question::Lower(_)) {
            facts.push((Msg::SettingsAskOthers, Msg::SettingsAskOthersAbout));
        }
        facts.push((Msg::SettingsAskRecorded, Msg::SettingsAskRecordedAbout));
        let command = match question {
            Question::Clear(clearing, _) => Command::ClearHistory(clearing),
            Question::Lower(lower) => Command::LowerLimits(lower.limits),
        };
        let go = Msg::SettingsAskGo {
            count: digits(removes.entries),
        };
        Some(
            Modal::new("clear-modal", title.text(cx), ModalKind::Question, focus)
                .about(words(Msg::SettingsAskAbout.text(cx)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .mb(px(14.))
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(tokens.line)
                        .bg(tokens.sunk)
                        .children(facts.into_iter().map(|(label, value)| {
                            div()
                                .flex()
                                .gap(px(14.))
                                .child(
                                    words(label.text(cx))
                                        .w(px(96.))
                                        .flex_none()
                                        .text_color(tokens.muted),
                                )
                                .child(words(value.text(cx)).flex_1().min_w_0())
                        })),
                )
                .space()
                .action(
                    Button::new("leave-question", Msg::CommonCancel.text(cx))
                        .safe(focus)
                        .on_click(
                            cx.listener(|screen, _, window, cx| screen.leave_question(window, cx)),
                        ),
                )
                .action(
                    Button::new("confirm-question", go.text(cx))
                        .kind(ButtonKind::Danger)
                        .on_click(cx.listener(move |screen, _, window, cx| {
                            screen.leave_question(window, cx);
                            screen.outbox.send(command.clone(), cx);
                        })),
                )
                .into_any_element(),
        )
    }

    pub fn main(
        &mut self,
        on_view: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (header, parts) = match self.page {
            SettingsPage::General => (
                self.header(Msg::SettingsGeneral, Msg::SettingsGeneralAbout, cx),
                self.general(cx),
            ),
            SettingsPage::History => (
                self.header(Msg::SettingsHistory, Msg::SettingsHistoryAbout, cx),
                self.history(cx),
            ),
        };
        let cleared = self
            .model
            .cleared
            .filter(|_| self.page == SettingsPage::History)
            .map(|cleared| {
                let message = Msg::SettingsDeleted {
                    count: digits(cleared.entries),
                    size: megabytes(cleared.bytes),
                };
                let view = Button::new("view-history", Msg::SettingsViewHistory.text(cx))
                    .on_click(move |_, window, cx| on_view(window, cx))
                    .into_any_element();
                banner("history-cleared", Tone::Done, &message, vec![view], cx)
            });
        let modal = self.question_modal(cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .children(cleared)
            .child(header)
            .child(
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(16.))
                    .children(parts),
            )
            .children(modal)
            .into_any_element()
    }
}

fn limit_names(before: HistoryLimits, after: HistoryLimits, cx: &App) -> (String, String) {
    let size = |limits: HistoryLimits| format!("{} MB", digits(limits.megabytes.get()));
    let days = |limits: HistoryLimits| {
        Msg::CommonDays {
            count: digits(limits.days.get()),
        }
        .text(cx)
        .to_string()
    };
    if before == after {
        let both = Msg::SettingsBoth {
            days: days(before),
            size: size(before),
        };
        let both = both.text(cx).to_string();
        (both.clone(), both)
    } else if before.megabytes == after.megabytes {
        (days(before), days(after))
    } else {
        (size(before), size(after))
    }
}

fn card(tokens: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(12.))
        .border_1()
        .border_color(tokens.line)
        .bg(tokens.sunk)
}

fn section(text: SharedString, is_first: bool) -> impl IntoElement {
    words(text)
        .mt(px(if is_first { 0. } else { 20. }))
        .mb(px(7.))
        .font_weight(FontWeight::SEMIBOLD)
}

fn picker<T: Clone + PartialEq + 'static>(dropdown: Dropdown<T>) -> Div {
    div().w(px(230.)).flex_none().child(dropdown.raised())
}

fn line(
    title: Msg,
    about: impl IntoElement,
    control: impl IntoElement,
    is_first: bool,
    cx: &App,
) -> Div {
    let tokens = tokens(cx);
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .min_h(px(58.))
        .pl(px(16.))
        .pr(px(14.))
        .py(px(9.))
        .when(!is_first, |line| {
            line.border_t_1().border_color(tokens.line)
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(title.text(cx)).font_weight(FontWeight::SEMIBOLD))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(tokens.muted)
                        .child(about),
                ),
        )
        .child(control)
}

fn limit_notice(
    id: &'static str,
    title: &Msg,
    about: &Msg,
    actions: impl IntoElement,
    cx: &App,
) -> AnyElement {
    let tokens = tokens(cx);
    div()
        .id(id)
        .test_support()
        .role(Role::Status)
        .flex()
        .items_center()
        .gap(px(12.))
        .pl(px(16.))
        .pr(px(14.))
        .py(px(12.))
        .border_t_1()
        .border_color(tokens.line)
        .rounded_b(px(11.))
        .bg(tokens.amber_bg)
        .child(
            div()
                .self_start()
                .mt(px(2.))
                .child(Icon::Warning.sized(16.).text_color(tokens.amber)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(title.text(cx)).font_weight(FontWeight::SEMIBOLD))
                .child(words(about.text(cx))),
        )
        .child(actions)
        .into_any_element()
}
