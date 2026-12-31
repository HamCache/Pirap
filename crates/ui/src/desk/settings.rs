use std::sync::{Arc, Weak};

use gpui_kit::{Context, Window};
use pirap_application::ports::{PruneReport, PruneRule};
use pirap_application::session::WorkspaceSession;
use pirap_application::{LimitChange as Changed, SettingChange};
use pirap_domain::{HistoryFilter, HistoryLimits};

use super::{Desk, trouble};
use crate::model::{BrokenSettings, Clearing, LimitChange, Stored};
use crate::parts::Toast;
use crate::text::Msg;

pub(super) fn stored(report: PruneReport) -> Stored {
    Stored {
        entries: report.removed,
        bytes: report.freed_bytes,
    }
}

fn rule(clearing: Clearing) -> Option<PruneRule> {
    match clearing {
        Clearing::OlderThanDays(days) => days
            .try_into()
            .ok()
            .map(|days| PruneRule::OlderThan { days }),
        Clearing::Everything => Some(PruneRule::Everything),
    }
}

impl Desk {
    pub(super) fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let book = self.backend.app.settings();
        let settings = book.current();
        self.settings_model.broken = book
            .trouble()
            .map(|trouble| trouble::of_the_settings(&trouble));
        self.settings_model.language = settings.language;
        self.settings_model.theme = settings.theme;
        self.settings_model.sidebar_width = settings.sidebar_width;
        self.settings_model.limits = settings.history;
        self.settings_model.limits_need_an_answer = settings.history_limits_need_an_answer;
        let model = self.settings_model.clone();
        let screen = self.shell.read(cx).settings.clone();
        screen.update(cx, |screen, cx| screen.set(model, window, cx));
    }

    pub(super) fn change_settings(
        &mut self,
        change: SettingChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.settings();
        self.backend.app.settings().change(change);
        if self.settings() != before {
            self.write_settings(window, cx);
        }
        self.show_settings(window, cx);
    }

    fn write_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_dirty = true;
        if self.saving.is_some() {
            return;
        }
        self.saving = Some(cx.spawn_in(window, async move |desk, cx| {
            loop {
                let next = desk.update(cx, |desk, _| {
                    if !std::mem::take(&mut desk.is_dirty) {
                        desk.saving = None;
                        return None;
                    }
                    Some(desk.backend.app.settings().clone())
                });
                let Ok(Some(book)) = next else {
                    return;
                };
                let written =
                    gpui_kit::AppContext::background_spawn(cx, async move { book.write().is_ok() })
                        .await;
                let _ = desk.update_in(cx, |desk, window, cx| {
                    desk.settings_written(written, window, cx);
                });
            }
        }));
    }

    fn settings_written(&mut self, is_ok: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_model.is_saved = is_ok;
        self.settings_model.save_failed = !is_ok;
        let is_told = matches!(
            self.settings_model.broken,
            Some(BrokenSettings::NewerFormat(_))
        );
        if !is_ok && !is_told {
            self.toast(Toast::Problem(Msg::SettingsSaveFailed), cx);
        }
        self.show_settings(window, cx);
    }

    pub(super) fn read_settings_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let book = self.backend.app.settings().clone();
        let reading = gpui_kit::AppContext::background_spawn(cx, async move { book.read_again() });
        cx.spawn_in(window, async move |desk, cx| {
            reading.await;
            let _ = desk.update_in(cx, |desk, window, cx| desk.use_settings(window, cx));
        })
        .detach();
    }

    fn use_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings();
        crate::text::speak(crate::text::Language::of(&settings.language), cx);
        crate::actions::set_menu_bar(settings.sidebar_is_hidden, cx);
        self.wear(window.appearance(), cx);
        let sidebar = self.shell.read(cx).sidebar.clone();
        sidebar.update(cx, |sidebar, cx| {
            sidebar.set_width(settings.sidebar_width, cx);
            sidebar.set_hidden(settings.sidebar_is_hidden, cx);
        });
        let git = self.shell.read(cx).git.clone();
        git.update(cx, |git, cx| git.set_layout(settings.changed_files, cx));
        self.chooser.recent = self.recent(cx);
        self.refresh_chooser(cx);
        self.show_settings(window, cx);
    }

    pub(super) fn measure_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_model.is_unread = false;
        self.in_background(
            window,
            cx,
            |session| {
                let counts = session.history_counts(&HistoryFilter::default(), "")?;
                Ok(Stored {
                    entries: counts.total() as u64,
                    bytes: session.history_size_in_bytes()?,
                })
            },
            |desk, measured: Result<_, pirap_application::session::SessionError>, window, cx| {
                desk.settings_model.is_unread |= measured.is_err();
                desk.settings_model.stored = measured.ok();
                desk.show_settings(window, cx);
            },
        );
    }

    pub(super) fn measure_clearing(
        &mut self,
        clearing: Clearing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_model.clearing != clearing {
            self.settings_model.clearing = clearing;
            self.settings_model.clears = None;
            self.show_settings(window, cx);
        }
        let Some(rule) = rule(clearing) else {
            return;
        };
        self.in_background(
            window,
            cx,
            move |session| session.preview_removal(rule),
            move |desk, report, window, cx| {
                if desk.settings_model.clearing == clearing {
                    desk.settings_model.is_unread |= report.is_err();
                    desk.settings_model.clears = report.ok().map(stored);
                    desk.show_settings(window, cx);
                }
            },
        );
    }

    pub(super) fn clear_history(
        &mut self,
        clearing: Clearing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rule) = rule(clearing) else {
            return;
        };
        self.in_background(
            window,
            cx,
            move |session| session.remove_history(rule),
            move |desk, report, window, cx| {
                match report {
                    Ok(report) => desk.settings_model.cleared = Some(stored(report)),
                    Err(error) => desk.complain(&error, cx),
                }
                desk.show_settings(window, cx);
                desk.measure_history(window, cx);
                desk.measure_clearing(clearing, window, cx);
            },
        );
    }

    fn is_in(&self, asked: Option<&Weak<WorkspaceSession>>) -> bool {
        let open = self.open.as_ref().map(|open| Arc::as_ptr(&open.session));
        asked.map(Weak::as_ptr) == open
    }

    pub(super) fn keep_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_model.lower = None;
        self.show_settings(window, cx);
    }

    pub(super) fn change_limits(
        &mut self,
        limits: HistoryLimits,
        is_confirmed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app = self.backend.app.clone();
        let session = self.open.as_ref().map(|open| open.session.clone());
        let asked = session.as_ref().map(Arc::downgrade);
        let changing = gpui_kit::AppContext::background_spawn(cx, async move {
            app.change_history_limits(limits, session.as_deref(), is_confirmed)
        });
        cx.spawn_in(window, async move |desk, cx| {
            let changed = changing.await;
            let _ = desk.update_in(cx, |desk, window, cx| match changed {
                Ok(Changed::WouldRemove(_)) if !desk.is_in(asked.as_ref()) => {}
                Ok(Changed::WouldRemove(report)) => {
                    desk.settings_model.lower = Some(LimitChange {
                        limits,
                        removes: stored(report),
                    });
                    desk.show_settings(window, cx);
                }
                Ok(Changed::Applied(report)) => {
                    desk.settings_model.lower = None;
                    if report.removed > 0 && desk.is_in(asked.as_ref()) {
                        desk.settings_model.cleared = Some(stored(report));
                    }
                    desk.settings_written(true, window, cx);
                    desk.measure_history(window, cx);
                    let clearing = desk.settings_model.clearing;
                    desk.measure_clearing(clearing, window, cx);
                }
                Err(error) => {
                    desk.complain(&error, cx);
                    desk.settings_model.save_failed = true;
                    desk.settings_model.is_saved = false;
                    desk.show_settings(window, cx);
                }
            });
        })
        .detach();
    }
}
