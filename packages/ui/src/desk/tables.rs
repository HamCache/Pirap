use gpui_kit::{Context, Entity, Window};
use pirap_application::EditError;
use pirap_application::session::{Landed, SessionError, VariablesText};
use pirap_components::Toast;
use pirap_domain::{DocKind, DocPath, SecretValue, VarName};

use pirap_text::Msg;

use super::Desk;
use crate::screens::environment::EnvironmentScreen;
use crate::screens::environment::model::Edit;
use crate::screens::history::branch_name;
use crate::screens::request::{RequestScreen, WhyRefused};
use crate::shared::variables::{AnswersVariables as _, EditsVariables};

enum TableOf {
    Environment(Entity<EnvironmentScreen>),
    Group(Entity<RequestScreen>),
}

pub(crate) fn is_a_group(document: &DocPath) -> bool {
    matches!(document.kind(), DocKind::Collection | DocKind::Folder)
}

impl Desk {
    fn table_of(&self, document: &DocPath, cx: &Context<Self>) -> TableOf {
        let shell = self.shell.read(cx);
        if is_a_group(document) {
            TableOf::Group(shell.request.clone())
        } else {
            TableOf::Environment(shell.environment.clone())
        }
    }

    pub(crate) fn visit_of(&self, document: &DocPath, cx: &Context<Self>) -> usize {
        match self.table_of(document, cx) {
            TableOf::Environment(screen) => screen.read(cx).table().visit(),
            TableOf::Group(screen) => screen.read(cx).table().visit(),
        }
    }

    pub(crate) fn reveal_in_the_table(
        &self,
        document: &DocPath,
        name: &VarName,
        value: SecretValue,
        visit: usize,
        cx: &mut Context<Self>,
    ) {
        match self.table_of(document, cx) {
            TableOf::Environment(screen) => screen.update(cx, |screen, cx| {
                screen.reveal(document, name, value, visit, cx);
            }),
            TableOf::Group(screen) => screen.update(cx, |screen, cx| {
                screen.reveal(document, name, value, visit, cx);
            }),
        }
    }

    pub(crate) fn copied(
        &self,
        document: &DocPath,
        name: VarName,
        is_done: bool,
        cx: &mut Context<Self>,
    ) {
        match self.table_of(document, cx) {
            TableOf::Environment(screen) => {
                screen.update(cx, |screen, cx| screen.copied(name, is_done, cx));
            }
            TableOf::Group(screen) => {
                screen.update(cx, |screen, cx| screen.copied(name, is_done, cx));
            }
        }
    }

    pub(crate) fn refresh_the_page_of(
        &mut self,
        document: &DocPath,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if is_a_group(document) {
            self.show_requests(window, cx);
        } else {
            self.refresh_environment(window, cx);
        }
    }

    pub(crate) fn take_the_edit(
        &mut self,
        edit: Edit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let document = edit.document.clone();
        let is_kept = self.keep_the_edit(edit, cx);
        match self.table_of(&document, cx) {
            TableOf::Environment(screen) => answer(&screen, is_kept, window, cx),
            TableOf::Group(screen) => answer(&screen, is_kept, window, cx),
        }
        self.refresh_the_page_of(&document, window, cx);
        self.flush(window, cx);
    }

    pub(crate) fn keep_the_last_edit(&mut self, cx: &mut Context<Self>) {
        let environment = self.shell.read(cx).environment.clone();
        self.keep_the_last_edit_of(&environment, cx);
        self.keep_the_last_edit_of_a_group(cx);
    }

    pub(crate) fn keep_the_last_edit_of_a_group(&mut self, cx: &mut Context<Self>) -> bool {
        let request = self.shell.read(cx).request.clone();
        let has_an_edit = self.keep_the_last_edit_of(&request, cx);
        let typed = request.read(cx).typed_texts(cx);
        let has_a_text = !typed.is_empty();
        for (before, text) in typed {
            let answer = self.keep_the_text(&before, &text, cx);
            request.update(cx, |screen, cx| {
                screen.text_is_answered(before.place(), answer, cx);
            });
        }
        has_an_edit || has_a_text
    }

    fn keep_the_text(
        &self,
        before: &VariablesText,
        text: &SecretValue,
        cx: &mut Context<Self>,
    ) -> Result<Option<VariablesText>, WhyRefused> {
        let Some(open) = &self.open else {
            return Err(WhyRefused::NotKept);
        };
        let place = before.place();
        match open.session.edit_variables_as_text(before, text.expose()) {
            Ok(Landed::OnTheShownBranch) => Ok(open.session.variables_as_text(place.path())),
            Ok(Landed::OnTheBranchItCameFrom) => {
                let message = Msg::ToastTypedElsewhere {
                    name: self.name_of(place.path()),
                    branch: branch_name(place.branch(), cx).to_string(),
                };
                self.toast(Toast::Done(message), cx);
                Ok(None)
            }
            Err(SessionError::Edit(EditError::Text(problem))) => Err(WhyRefused::Line(problem)),
            Err(SessionError::Edit(EditError::ChangedMeanwhile)) => {
                Err(WhyRefused::ChangedMeanwhile)
            }
            Err(error) => {
                self.complain(&error, cx);
                Err(WhyRefused::NotKept)
            }
        }
    }

    fn keep_the_last_edit_of<Screen: EditsVariables>(
        &mut self,
        screen: &Entity<Screen>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(edit) = screen.update(cx, Screen::last_edit) else {
            return false;
        };
        let is_kept = self.keep_the_edit(edit, cx);
        screen.update(cx, |screen, _| {
            if is_kept {
                screen.edit_is_kept();
            } else {
                screen.edit_waits();
            }
        });
        true
    }
}

fn answer<Screen: EditsVariables>(
    screen: &Entity<Screen>,
    is_kept: bool,
    window: &mut Window,
    cx: &mut Context<Desk>,
) {
    screen.update(cx, |screen, cx| {
        if is_kept {
            screen.edit_is_kept();
        } else {
            screen.edit_is_refused(window, cx);
        }
    });
}
