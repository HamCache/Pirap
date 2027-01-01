use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::{Context, Window};
use pirap_application::session::{KeptOfTheBody, Reopened, WorkspaceSession};
use pirap_components::Toast;
use pirap_domain::{BranchKey, DocPath, LoggedEntry, RedactedText};
use pirap_text::Msg;

use super::sending::TabKey;
use crate::desk::Desk;
use crate::screens::request::model::GroupChoice;
use crate::screens::request::sections::Section;
use crate::shared::Menu;

struct Note {
    home: Option<DocPath>,
    body: KeptOfTheBody,
    is_read: bool,
}

#[derive(Default)]
pub(super) struct ReopenedTabs(HashMap<TabKey, Note>);

impl ReopenedTabs {
    pub fn line(&self, key: &TabKey) -> Option<KeptOfTheBody> {
        let note = self.0.get(key)?;
        (!note.is_read).then_some(note.body)
    }

    pub fn home_among<'a>(
        &self,
        groups: &'a [GroupChoice],
        key: &TabKey,
    ) -> Option<&'a GroupChoice> {
        let home = self.0.get(key)?.home.as_ref()?;
        groups.iter().find(|group| group.path == *home)
    }

    pub fn forget_the_gone(&mut self, session: &WorkspaceSession, branch: &BranchKey) {
        if session.current_branch() == *branch {
            self.0
                .retain(|(on, path), _| on != branch || session.request_item(path).is_some());
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = &TabKey> {
        self.0.keys()
    }

    pub fn rename(&mut self, from: &TabKey, to: &TabKey) {
        let note = self.0.remove(from);
        self.0.extend(note.map(|note| (to.clone(), note)));
    }

    pub fn follow(&mut self, from: &BranchKey, to: &BranchKey) {
        let notes = std::mem::take(&mut self.0).into_iter();
        let moved = notes.map(|((on, path), note)| {
            let on = if on == *from { to.clone() } else { on };
            ((on, path), note)
        });
        self.0 = moved.collect();
    }
}

fn has_an_emptied_header(session: &WorkspaceSession, path: &DocPath) -> bool {
    let request = session.request(path).unwrap_or_default();
    let mut headers = request.headers.iter();
    headers.any(|header| !header.enabled && header.value.is_empty())
}

impl Desk {
    pub(super) fn reopen_request(
        &mut self,
        entry: Arc<LoggedEntry<RedactedText>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.in_background(
            window,
            cx,
            move |session| session.reopen(&entry),
            |desk, reopened, window, cx| {
                let history = desk.shell.read(cx).history.clone();
                match reopened {
                    Ok(Some(reopened)) => {
                        history.update(cx, |screen, cx| screen.entry_reopened(window, cx));
                        desk.show_the_reopened(reopened, window, cx);
                    }
                    Ok(None) | Err(_) => {
                        history.update(cx, |screen, cx| screen.entry_not_reopened(cx));
                        desk.toast(Toast::Problem(Msg::HistoryNewtabFailed), cx);
                    }
                }
            },
        );
    }

    fn show_the_reopened(
        &mut self,
        reopened: Reopened,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        let Reopened { path, home, body } = reopened;
        let has_empty_header = has_an_emptied_header(&open.session, &path);
        let note = Note {
            home,
            body,
            is_read: false,
        };
        let key = (open.session.current_branch(), path);
        open.request.reopened.0.insert(key, note);
        if self.shell.read(cx).is_at(Menu::History) {
            self.shell
                .update(cx, |shell, cx| shell.show(Menu::Request, cx));
        }
        self.show_requests(window, cx);
        if has_empty_header {
            let screen = self.shell.read(cx).request.clone();
            screen.update(cx, |screen, cx| {
                screen.show_section(Section::Headers, window, cx);
            });
        }
        self.flush(window, cx);
    }

    pub(super) fn close_the_reopened_line(
        &mut self,
        path: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = self.key_of_request(path);
        if let (Some(key), Some(open)) = (key, &mut self.open)
            && let Some(note) = open.request.reopened.0.get_mut(&key)
        {
            note.is_read = true;
        }
        self.show_requests(window, cx);
    }
}
