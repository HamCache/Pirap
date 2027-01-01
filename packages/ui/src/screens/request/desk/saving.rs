use gpui_kit::{Context, Window};
use pirap_application::save_guard::{Answer, Answers, Finding, Remedy};
use pirap_application::session::{
    MoveOutcome, NewName, SaveOutcome, SessionError, WorkspaceSession,
};
use pirap_components::Toast;
use pirap_domain::{Actor, BranchKey, DocPath, TabMenu};
use pirap_text::Msg;

use super::Asked;
use super::guarded::guarded;
use crate::desk::Desk;
use crate::screens::request::group::GroupKind;
use crate::screens::request::model::{
    GuardAnswer, HeaderSetChange, RequestGuard, SaveInto, SavedAs, Spot, ToFix, chosen_for_a_set,
};

#[derive(Clone)]
pub(super) struct Saving {
    path: DocPath,
    into: Option<(DocPath, NewName)>,
    closes: bool,
    answers: Answers,
    is_as_typed: bool,
    is_all_not_secret: bool,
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
            is_all_not_secret: false,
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

    fn work(
        &self,
        session: &WorkspaceSession,
        asked_on: &BranchKey,
    ) -> Result<(SaveOutcome, DocPath), SessionError> {
        if let Some(change) = &self.header_sets {
            if !session.is_still_on(asked_on) {
                return Err(SessionError::BranchMoved);
            }
            let outcome = self.change_header_sets(session, change)?;
            return Ok((outcome, self.path.clone()));
        }
        match &self.into {
            Some((group, name)) => {
                let (path, answers) = (&self.path, &self.answers);
                let actor = &Actor::User;
                let saved = session.save_new_request(path, group, name, answers, actor);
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

    fn group(&self, session: &WorkspaceSession) -> Option<String> {
        match &self.saving.into {
            Some((group, _)) => Some(collection_of(session, group)),
            None => keeper_of_the_secrets_of(session, &self.saving.path),
        }
    }

    fn moves_first(&self) -> bool {
        self.saving.into.is_none() && self.saving.header_sets.is_none()
    }

    pub fn model(&self, session: &WorkspaceSession) -> RequestGuard {
        let path = self.saving.path.clone();
        if self.saving.header_sets.is_some() {
            let globals = DocPath::globals();
            return RequestGuard {
                path,
                file: DocPath::workspace().as_str().to_owned().into(),
                group: session.title_of(&globals).into(),
                values: self.fields(session, &globals),
                moves_first: false,
            };
        }
        let stem = match &self.saving.into {
            Some((_, name)) => name.as_str().to_owned(),
            None => path.file_stem().to_owned(),
        };
        let home = match &self.saving.into {
            Some((group, _)) => {
                let outer = group.groups_around().into_iter().last();
                outer.unwrap_or_else(|| group.clone())
            }
            None => path.clone(),
        };
        let group = self.group(session);
        RequestGuard {
            values: self.fields(session, &home),
            path,
            file: format!("{stem}.yaml").into(),
            group: group.unwrap_or_default().into(),
            moves_first: self.moves_first(),
        }
    }

    fn fields(
        &self,
        session: &WorkspaceSession,
        home: &DocPath,
    ) -> Vec<crate::screens::request::model::GuardedField> {
        let names = session.names_of_the_moves(home, &self.findings);
        let fields = self.findings.iter().enumerate();
        fields
            .map(|(index, finding)| {
                let names = names.get(index).map(Vec::as_slice);
                guarded(finding, names.unwrap_or_default())
            })
            .collect()
    }
}

fn keeper_of_the_secrets_of(session: &WorkspaceSession, path: &DocPath) -> Option<String> {
    match GroupKind::of(path) {
        Some(_) => Some(session.title_of(path)),
        None => (path.enclosing_group()).map(|group| collection_of(session, &group)),
    }
}

fn collection_of(session: &WorkspaceSession, group: &DocPath) -> String {
    let above = session.titles_above(group).into_iter().next();
    above.unwrap_or_else(|| session.title_of(group))
}

pub(super) struct Waiting {
    guarding: Guarding,
    edits: u64,
}

impl Waiting {
    fn is_over(&self, session: &WorkspaceSession) -> bool {
        let saving = &self.guarding.saving;
        let item = session.request_item(&saving.path);
        let has_a_draft = item.is_some_and(|item| item.draft.is_some());
        saving.header_sets.is_none() && !has_a_draft
    }
}

impl Desk {
    pub(super) fn edits_of_requests(&self) -> u64 {
        self.open.as_ref().map_or(0, |open| open.request.edits)
    }

    fn is_still_on(&self, asked_on: Option<&BranchKey>) -> bool {
        let open = self.open.as_ref().zip(asked_on);
        open.is_some_and(|(open, asked_on)| open.session.is_still_on(asked_on))
    }

    fn is_busy_since(&self, edits: u64, window: &Window, cx: &Context<Self>) -> bool {
        let shell = self.shell.read(cx);
        if self.edits_of_requests() == edits {
            shell.is_choosing() || shell.has_modal(cx)
        } else {
            shell.is_busy(window, cx)
        }
    }

    pub(super) fn ask_late(
        &mut self,
        asked: Asked,
        edits: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_busy_since(edits, window, cx) {
            return self.ask_about_request(Some(asked), window, cx);
        }
        let Some(open) = &mut self.open else {
            return;
        };
        let name = open.session.title_of(asked.path());
        match asked {
            Asked::Guard(guarding) => {
                open.request.waiting = Some(Waiting { guarding, edits });
                self.toast(Toast::Problem(Msg::ToastSaveWaits { name }), cx);
            }
            Asked::Across(_) => self.toast(Toast::Problem(Msg::TreeWaits { name }), cx),
            Asked::Close(_)
            | Asked::Discard(_)
            | Asked::SaveTo { .. }
            | Asked::HeaderSetName { .. }
            | Asked::DeleteHeaderSet { .. }
            | Asked::Changes { .. }
            | Asked::DeleteFromTree(_) => {}
        }
    }

    pub(super) fn forget_what_waits(&mut self, path: &DocPath) {
        if let Some(open) = &mut self.open {
            let is_this = |waiting: &mut Waiting| waiting.guarding.saving.path == *path;
            let _ = open.request.waiting.take_if(is_this);
        }
    }

    pub(super) fn ask_what_waited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = (self.open.as_ref()).and_then(|open| open.request.waiting.as_ref());
        let Some(edits) = waiting.map(|waiting| waiting.edits) else {
            return;
        };
        if self.is_busy_since(edits, window, cx) {
            return;
        }
        let Some(open) = &mut self.open else {
            return;
        };
        let waited = open.request.waiting.take();
        if let Some(waited) = waited.filter(|waiting| !waiting.is_over(&open.session)) {
            self.ask_about_request(Some(Asked::Guard(waited.guarding)), window, cx);
        }
    }

    pub(super) fn save_request_to(
        &mut self,
        path: DocPath,
        into: SaveInto,
        name: NewName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.open.as_ref();
        let asked_on = open.map(|open| open.branch.clone());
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
                move |desk, created, window, cx| match created {
                    Ok(_) if !desk.is_still_on(asked_on.as_ref()) => {
                        desk.complain(&SessionError::BranchMoved, cx);
                        desk.show_requests(window, cx);
                    }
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
        let Some(open) = &mut self.open else {
            return;
        };
        open.request.to_fix = None;
        let edits = open.request.edits;
        let branch = open.branch.clone();
        let (work, asked_on) = (saving.clone(), branch.clone());
        self.in_background(
            window,
            cx,
            move |session| work.work(session, &asked_on),
            move |desk, saved, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                let now_on = open.session.overview().head.branch;
                let has_moved = [&open.branch, &now_on].into_iter().any(|on| *on != branch);
                match saved {
                    Ok((SaveOutcome::Saved { .. }, _)) if saving.header_sets.is_some() => {
                        if let Some(HeaderSetChange::Add(name)) = &saving.header_sets {
                            let name = name.trim().to_owned();
                            desk.toast(Toast::Done(Msg::HeadersSetSaved { name }), cx);
                        }
                    }
                    Ok((SaveOutcome::Saved { labelled, moved_to }, path)) => {
                        let count = labelled.len() + moved_to.len();
                        let group = keeper_of_the_secrets_of(&open.session, &path);
                        let saved = match group {
                            _ if saving.is_as_typed => SavedAs::AsTyped,
                            _ if saving.is_all_not_secret => SavedAs::NotSecret,
                            Some(group) if count > 0 => SavedAs::Moved {
                                count,
                                group: group.into(),
                            },
                            Some(_) | None => SavedAs::Plainly,
                        };
                        if saving.closes && !has_moved {
                            open.session.close_tab(TabMenu::Request, &path);
                        }
                        let from = (branch.clone(), saving.path.clone());
                        let to = (branch, path.clone());
                        if !saving.closes {
                            open.request.rename_the_runs(&from, &to);
                        } else if !has_moved {
                            open.request.forget_the_runs(&from);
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
                            desk.ask_late(Asked::Guard(guarding), edits, window, cx);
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
        let now = self.backend.clock.now();
        let Some(open) = &mut self.open else {
            return;
        };
        let is_yes = matches!(answer, GuardAnswer::SaveAsItIs);
        if is_yes && !open.request.held.can_be_approved(now) {
            return;
        }
        let is_this = |asked: &mut Asked| matches!(asked, Asked::Guard(_)) && asked.path() == path;
        let Some(Asked::Guard(guarding)) = open.request.asked.take_if(is_this) else {
            return;
        };
        let (not_secret, at) = match answer {
            GuardAnswer::SaveAsItIs => {
                return self.save_anyway(guarding, |_| Answer::SaveAsItIs, true, window, cx);
            }
            GuardAnswer::Move { not_secret } => {
                let given = |index| {
                    if not_secret.contains(&index) {
                        Answer::NotASecret
                    } else {
                        Answer::KeepSecret
                    }
                };
                return self.save_anyway(guarding, given, false, window, cx);
            }
            GuardAnswer::Fix { not_secret } => (not_secret, None),
            GuardAnswer::Show { not_secret, at } => (not_secret, Some(*at)),
        };
        self.fix_by_hand(guarding, not_secret, at, window, cx);
    }

    fn save_anyway(
        &mut self,
        guarding: Guarding,
        given: impl Fn(usize) -> Answer,
        is_as_typed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Guarding { saving, findings } = guarding;
        let is_all_not_secret = (0..findings.len()).all(|index| given(index) == Answer::NotASecret);
        let saving = Saving {
            answers: answered(&saving.answers, &findings, given),
            is_as_typed,
            is_all_not_secret,
            ..saving
        };
        self.show_requests(window, cx);
        self.save_with_answers(saving, window, cx);
    }

    fn fix_by_hand(
        &mut self,
        guarding: Guarding,
        not_secret: &[usize],
        at: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moves = at.is_none() && guarding.moves_first();
        let Some(open) = &mut self.open else {
            return;
        };
        let session = open.session.clone();
        let path = guarding.saving.path.clone();
        let fields = guarding.fields(&session, &path);
        let places: Vec<Option<Spot>> = (fields.iter().enumerate())
            .filter(|(index, field)| !field.can_be_moved && !not_secret.contains(index))
            .map(|(_, field)| field.spot)
            .collect();
        if guarding.saving.header_sets.is_some() {
            self.show_requests(window, cx);
            return;
        }
        open.session.open_tab(TabMenu::Request, &path);
        open.request.to_fix = None;
        let group = keeper_of_the_secrets_of(&session, &path);
        let to_fix = ToFix {
            number: super::number_of_this_time(),
            first: at.unwrap_or_default(),
            moved: 0,
            group: group.unwrap_or_default().into(),
            places,
        };
        if !moves {
            open.request.to_fix = Some((path, to_fix));
            self.show_requests(window, cx);
            return;
        }
        let Guarding { saving, findings } = guarding;
        let answers = answered(&saving.answers, &findings, |index| {
            if not_secret.contains(&index) {
                Answer::NotASecret
            } else if findings[index].remedy == Remedy::EditByHand {
                Answer::SaveAsItIs
            } else {
                Answer::KeepSecret
            }
        });
        let edits = self.edits_of_requests();
        let moving = path.clone();
        self.show_requests(window, cx);
        self.in_background(
            window,
            cx,
            move |session| session.move_out_of_the_draft(&moving, &answers),
            move |desk, moved, window, cx| {
                let Some(open) = &mut desk.open else {
                    return;
                };
                match moved {
                    Ok(MoveOutcome::Moved(names)) => {
                        let to_fix = ToFix {
                            moved: names.len(),
                            ..to_fix
                        };
                        open.request.to_fix = Some((path, to_fix));
                    }
                    Ok(MoveOutcome::NeedsAnswer(findings)) => {
                        let guarding = Guarding { saving, findings };
                        desk.ask_late(Asked::Guard(guarding), edits, window, cx);
                    }
                    Ok(MoveOutcome::Conflict) => {}
                    Err(error) => desk.tell_not_saved(&error, &path, cx),
                }
                desk.show_requests(window, cx);
                desk.flush(window, cx);
            },
        );
    }
}

fn answered(before: &Answers, findings: &[Finding], given: impl Fn(usize) -> Answer) -> Answers {
    let findings = findings.iter().enumerate();
    findings.fold(before.clone(), |answers, (index, finding)| {
        answers.with(finding, given(index))
    })
}
