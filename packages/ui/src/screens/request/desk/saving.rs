use gpui_kit::{Context, Window};
use pirap_application::save_guard::{Answer, Answers, Finding, Remedy};
use pirap_application::session::{NewName, SaveOutcome, SessionError, WorkspaceSession};
use pirap_components::Toast;
use pirap_domain::{Actor, DocPath, TabMenu};
use pirap_text::Msg;

use super::Asked;
use crate::desk::Desk;
use crate::screens::environment::desk::place_name;
use crate::screens::request::model::{
    GuardAnswer, GuardedField, HeaderSetChange, RequestGuard, SaveInto, SavedAs, chosen_for_a_set,
};

#[derive(Clone)]
pub(super) struct Saving {
    path: DocPath,
    into: Option<(DocPath, NewName)>,
    closes: bool,
    answers: Answers,
    is_as_typed: bool,
    header_sets: Option<HeaderSetChange>,
}

pub(super) struct Guarding {
    saving: Saving,
    findings: Vec<Finding>,
}

impl Saving {
    pub fn of(path: DocPath, closes: bool) -> Self {
        Self {
            path,
            into: None,
            closes,
            answers: Answers::default(),
            is_as_typed: false,
            header_sets: None,
        }
    }

    pub fn of_header_sets(path: DocPath, change: HeaderSetChange) -> Self {
        Self {
            header_sets: Some(change),
            ..Self::of(path, false)
        }
    }

    fn change_header_sets(
        &self,
        session: &WorkspaceSession,
        change: &HeaderSetChange,
    ) -> Result<SaveOutcome, SessionError> {
        let (answers, actor) = (&self.answers, &Actor::User);
        match change {
            HeaderSetChange::Add(name) => {
                let request = session.request(&self.path).unwrap_or_default();
                let rows = chosen_for_a_set(&request.headers);
                session.save_header_set(name, rows, answers, actor)
            }
            HeaderSetChange::Rename { from, to } => {
                session.rename_header_set(from, to, answers, actor)
            }
            HeaderSetChange::Delete(name) => session.delete_header_set(name, answers, actor),
        }
    }

    fn work(&self, session: &WorkspaceSession) -> Result<(SaveOutcome, DocPath), SessionError> {
        if let Some(change) = &self.header_sets {
            let outcome = self.change_header_sets(session, change)?;
            return Ok((outcome, self.path.clone()));
        }
        match &self.into {
            Some((group, name)) => {
                let (path, answers) = (&self.path, &self.answers);
                let saved = session.save_new_request(path, group, name, answers, &Actor::User);
                let (outcome, target) = saved?;
                Ok((outcome, target.unwrap_or_else(|| path.clone())))
            }
            None => {
                let outcome = session.save(&self.path, &self.answers, &Actor::User)?;
                Ok((outcome, self.path.clone()))
            }
        }
    }
}

impl Guarding {
    pub fn path(&self) -> &DocPath {
        &self.saving.path
    }

    fn group(&self) -> Option<DocPath> {
        let into = self.saving.into.as_ref();
        let group = into.map(|(group, _)| group.clone());
        group.or_else(|| self.saving.path.enclosing_group())
    }

    pub fn model(&self, session: &WorkspaceSession) -> RequestGuard {
        let field = |finding: &Finding| GuardedField {
            place: place_name(&finding.place),
            value: finding.text(),
            can_be_moved: finding.remedy != Remedy::EditByHand,
        };
        let values = self.findings.iter().map(field).collect();
        if self.saving.header_sets.is_some() {
            return RequestGuard {
                path: self.saving.path.clone(),
                file: DocPath::workspace().as_str().to_owned().into(),
                group: session.title_of(&DocPath::globals()).into(),
                values,
            };
        }
        let stem = match &self.saving.into {
            Some((_, name)) => name.as_str().to_owned(),
            None => self.saving.path.file_stem().to_owned(),
        };
        let group = self.group().map(|group| collection_of(session, &group));
        RequestGuard {
            path: self.saving.path.clone(),
            file: format!("{stem}.yaml").into(),
            group: group.unwrap_or_default().into(),
            values,
        }
    }
}

fn collection_of(session: &WorkspaceSession, group: &DocPath) -> String {
    let above = session.titles_above(group).into_iter().next();
    above.unwrap_or_else(|| session.title_of(group))
}

impl Desk {
    pub(super) fn save_request_to(
        &mut self,
        path: DocPath,
        into: SaveInto,
        name: NewName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.open.as_ref();
        let closes = open.is_some_and(|open| {
            matches!(
                &open.request.asked,
                Some(Asked::SaveTo { closes: true, .. })
            )
        });
        self.ask_about_request(None, window, cx);
        let saving = move |group| Saving {
            into: Some((group, name)),
            ..Saving::of(path, closes)
        };
        match into {
            SaveInto::Group(group) => self.save_with_answers(saving(group), window, cx),
            SaveInto::NewCollection(collection) => self.in_background(
                window,
                cx,
                move |session| session.create_collection(&collection, &Actor::User),
                |desk, created, window, cx| match created {
                    Ok(group) => desk.save_with_answers(saving(group), window, cx),
                    Err(error) => {
                        desk.complain_about_the_tree(error, cx);
                        desk.show_requests(window, cx);
                    }
                },
            ),
        }
    }

    pub(super) fn save_with_answers(
        &mut self,
        saving: Saving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let work = saving.clone();
        let branch = self.open.as_ref().map(|open| open.branch.clone());
        self.in_background(
            window,
            cx,
            move |session| work.work(session),
            move |desk, saved, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                let now_on = open.session.overview().head.branch;
                let has_moved = [&open.branch, &now_on]
                    .into_iter()
                    .any(|on| Some(on) != branch.as_ref());
                match saved {
                    Ok((SaveOutcome::Saved { .. }, _)) if saving.header_sets.is_some() => {
                        if let Some(HeaderSetChange::Add(name)) = &saving.header_sets {
                            let name = name.trim().to_owned();
                            desk.toast(Toast::Done(Msg::HeadersSetSaved { name }), cx);
                        }
                    }
                    Ok((SaveOutcome::Saved { labelled, moved_to }, path)) => {
                        let count = labelled.len() + moved_to.len();
                        let group = path.enclosing_group();
                        let saved = match group {
                            _ if saving.is_as_typed => SavedAs::AsTyped,
                            Some(group) if count > 0 => SavedAs::Moved {
                                count,
                                group: collection_of(&open.session, &group).into(),
                            },
                            Some(_) | None => SavedAs::Plainly,
                        };
                        if saving.closes && !has_moved {
                            open.session.close_tab(TabMenu::Request, &path);
                        }
                        if let Some(branch) = &branch {
                            let from = (branch.clone(), saving.path.clone());
                            let to = (branch.clone(), path.clone());
                            if !saving.closes {
                                open.request.rename_the_runs(&from, &to);
                            } else if !has_moved {
                                open.request.forget_the_runs(&from);
                            }
                        }
                        if !has_moved {
                            open.request.saved = Some((path, saved));
                        }
                    }
                    Ok((
                        SaveOutcome::NeedsAnswer(findings) | SaveOutcome::EditByHand(findings),
                        _,
                    )) => {
                        if has_moved {
                            desk.complain(&SessionError::BranchMoved, cx);
                        } else {
                            let guarding = Guarding { saving, findings };
                            open.request.asked = Some(Asked::Guard(guarding));
                        }
                    }
                    Ok((SaveOutcome::Conflict, _)) if saving.header_sets.is_some() => {
                        desk.toast(Toast::Problem(Msg::HeadersSetConflict), cx);
                    }
                    Ok((SaveOutcome::Conflict, path)) if saving.closes && !has_moved => {
                        open.session.open_tab(TabMenu::Request, &path);
                    }
                    Ok((SaveOutcome::NothingToSave | SaveOutcome::Conflict, _)) => {}
                    Err(error) if saving.header_sets.is_some() => desk.complain(&error, cx),
                    Err(error) => desk.tell_not_saved(&error, &saving.path, cx),
                }
                desk.show_requests(window, cx);
                desk.flush(window, cx);
            },
        );
    }

    pub(super) fn answer_request_guard(
        &mut self,
        path: &DocPath,
        answer: &GuardAnswer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        let is_this = |asked: &mut Asked| matches!(asked, Asked::Guard(_)) && asked.path() == path;
        let Some(Asked::Guard(guarding)) = open.request.asked.take_if(is_this) else {
            return;
        };
        let Guarding { saving, findings } = guarding;
        let answers = findings.iter().enumerate();
        let answers = answers.fold(saving.answers.clone(), |answers, (index, finding)| {
            let given = match answer {
                GuardAnswer::SaveAsItIs => Answer::SaveAsItIs,
                GuardAnswer::Move { not_secret } if not_secret.contains(&index) => {
                    Answer::NotASecret
                }
                GuardAnswer::Move { .. } => Answer::KeepSecret,
            };
            answers.with(finding, given)
        });
        let saving = Saving {
            answers,
            is_as_typed: *answer == GuardAnswer::SaveAsItIs,
            ..saving
        };
        self.show_requests(window, cx);
        self.save_with_answers(saving, window, cx);
    }
}
