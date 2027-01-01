use gpui_kit::{Context, Window};
use pirap_domain::{BranchKey, DocPath};

use crate::desk::Desk;
use crate::screens::request::inputs::Visit;
use crate::screens::request::model::SecretCommand;

#[derive(PartialEq)]
struct Place {
    branch: BranchKey,
    visit: Option<Visit>,
}

impl Desk {
    fn place_of_the_secrets(&self, path: &DocPath, cx: &Context<Self>) -> Option<Place> {
        let screen = self.shell.read(cx).request.read(cx);
        let page = screen.model.page.as_ref();
        page.filter(|page| page.item.path == *path)?;
        Some(Place {
            branch: self.open.as_ref()?.branch.clone(),
            visit: screen.visit_of_the_secrets(),
        })
    }

    pub(super) fn obey_secret(
        &mut self,
        command: SecretCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (SecretCommand::Reveal { path, .. } | SecretCommand::Copy { path, .. }) = &command;
        let (asked, path) = (path.clone(), path.clone());
        let Some(place) = self.place_of_the_secrets(&path, cx) else {
            return;
        };
        let is_still_there = move |desk: &Self, cx: &Context<Self>| {
            desk.place_of_the_secrets(&path, cx).as_ref() == Some(&place)
        };
        let screen = self.shell.read(cx).request.clone();
        match command {
            SecretCommand::Reveal {
                slot, is_to_type, ..
            } => {
                let wanted = slot.clone();
                self.in_background(
                    window,
                    cx,
                    move |session| session.reveal_field(&asked, &wanted),
                    move |desk, value, window, cx| match value {
                        Ok(value) if is_still_there(desk, cx) => {
                            screen.update(cx, |screen, cx| {
                                screen.show_secret(&slot, &value, is_to_type, window, cx);
                            });
                        }
                        Ok(_) => {}
                        Err(error) => desk.complain(&error, cx),
                    },
                );
            }
            SecretCommand::Copy { slot, .. } => {
                let wanted = slot.clone();
                self.in_background(
                    window,
                    cx,
                    move |session| session.copy_field(&asked, &wanted),
                    move |desk, value, _, cx| {
                        if !is_still_there(desk, cx) {
                            return;
                        }
                        let is_done = value.is_ok_and(|value| desk.backend.clipboard.put(&value));
                        screen.update(cx, |screen, cx| screen.secret_copied(slot, is_done, cx));
                    },
                );
            }
        }
    }
}
