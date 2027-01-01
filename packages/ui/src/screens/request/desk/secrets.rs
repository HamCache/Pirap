use gpui_kit::{Context, Window};
use pirap_domain::DocPath;

use crate::desk::Desk;
use crate::screens::request::model::SecretCommand;

impl Desk {
    fn is_on_screen(&self, path: &DocPath, cx: &Context<Self>) -> bool {
        let screen = self.shell.read(cx).request.read(cx);
        let page = screen.model.page.as_ref();
        page.is_some_and(|page| page.item.path == *path)
    }

    pub(super) fn obey_secret(
        &mut self,
        command: SecretCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let branch = self.open.as_ref().map(|open| open.branch.clone());
        match command {
            SecretCommand::Reveal {
                path,
                slot,
                is_to_type,
            } => {
                let (asked, wanted) = (path.clone(), slot.clone());
                let screen = self.shell.read(cx).request.clone();
                let visit = screen.read(cx).visit_of_the_secrets();
                self.in_background(
                    window,
                    cx,
                    move |session| session.reveal_field(&asked, &wanted),
                    move |desk, value, window, cx| match value {
                        Ok(value) => {
                            let now = desk.open.as_ref().map(|open| &open.branch);
                            if now != branch.as_ref() || !desk.is_on_screen(&path, cx) {
                                return;
                            }
                            if screen.read(cx).visit_of_the_secrets() != visit {
                                return;
                            }
                            screen.update(cx, |screen, cx| {
                                screen.show_secret(&slot, &value, is_to_type, window, cx);
                            });
                        }
                        Err(error) => desk.complain(&error, cx),
                    },
                );
            }
            SecretCommand::Copy { path, slot } => {
                let wanted = slot.clone();
                self.in_background(
                    window,
                    cx,
                    move |session| session.copy_field(&path, &wanted),
                    move |desk, value, _, cx| {
                        let is_done = value.is_ok_and(|value| desk.backend.clipboard.put(&value));
                        let screen = desk.shell.read(cx).request.clone();
                        screen.update(cx, |screen, cx| screen.secret_copied(slot, is_done, cx));
                    },
                );
            }
        }
    }
}
