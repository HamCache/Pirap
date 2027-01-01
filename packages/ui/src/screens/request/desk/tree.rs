use std::sync::Arc;

use gpui_kit::{Context, SharedString, Window};
use pirap_application::session::{
    MovePreview, MoveUndo, Moved, NewName, Place, SessionError, Step, TreeError, TreeItem,
    TreeKind, WorkspaceSession,
};
use pirap_components::{Offer, Toast};
use pirap_domain::{Actor, BranchKey, DocPath};
use pirap_text::Msg;

use super::{Asked, number_of_this_time};
use crate::desk::Desk;
use crate::screens::request::model::{
    Destination, Landing, MoveNote, Moving, Question, RequestCommand, TreeCommand, TreeNotes,
};

#[derive(Clone)]
pub(super) enum Change {
    Move {
        item: DocPath,
        name: Option<NewName>,
        place: Place,
    },
    Copy {
        item: DocPath,
        name: NewName,
        place: Place,
    },
}

impl Change {
    pub(super) fn item(&self) -> &DocPath {
        match self {
            Self::Move { item, .. } | Self::Copy { item, .. } => item,
        }
    }

    fn place(&self) -> &Place {
        match self {
            Self::Move { place, .. } | Self::Copy { place, .. } => place,
        }
    }

    fn name_of_the_moved(&self) -> Option<&NewName> {
        match self {
            Self::Move { name, .. } => name.as_ref(),
            Self::Copy { .. } => None,
        }
    }
}

pub(super) struct Across {
    pub change: Change,
    told: MovePreview,
    branch: BranchKey,
}

#[derive(Default)]
pub(super) struct TreeDesk {
    moving: Option<DocPath>,
    undo: Option<(MoveUndo, DocPath)>,
    said: Option<Msg>,
    number_said: u64,
    landing: Option<Landing>,
}

impl TreeDesk {
    fn say(&mut self, message: Msg, undo: Option<(MoveUndo, DocPath)>) {
        self.said = Some(message);
        self.undo = undo;
        self.number_said = number_of_this_time();
    }

    fn land_on(&mut self, path: DocPath) {
        self.landing = Some(Landing {
            path,
            number: number_of_this_time(),
        });
    }

    fn fall_silent(&mut self) {
        self.said = None;
        self.undo = None;
    }

    pub(super) fn notes(&self, session: &WorkspaceSession) -> TreeNotes {
        TreeNotes {
            moving: (self.moving.as_ref()).and_then(|item| destinations(session, item)),
            note: self.said.clone().map(|words| MoveNote {
                words,
                can_undo: self.undo.is_some(),
                number: self.number_said,
            }),
            landing: self.landing.clone(),
        }
    }
}

fn item_in(tree: &[TreeItem], path: &DocPath) -> Option<TreeItem> {
    tree.iter().find(|item| item.path == *path).cloned()
}

fn name_of(session: &WorkspaceSession, path: &DocPath) -> String {
    item_in(&session.tree(), path).map_or_else(String::new, |item| item.name)
}

fn collection_of(item: &DocPath) -> DocPath {
    let above = std::iter::successors(item.enclosing_group(), DocPath::enclosing_group);
    above.last().unwrap_or_else(|| item.clone())
}

fn destinations(session: &WorkspaceSession, item: &DocPath) -> Option<Moving> {
    let tree = session.tree();
    let moved = item_in(&tree, item)?;
    let here = item.enclosing_group();
    let places = tree
        .iter()
        .filter(|place| !matches!(place.kind, TreeKind::Request { .. }))
        .filter(|place| place.path != *item && !item.holds(&place.path))
        .map(|place| Destination {
            path: place.path.clone(),
            name: SharedString::from(place.name.clone()),
            level: place.depth,
            is_here: here.as_ref() == Some(&place.path),
        })
        .collect();
    Some(Moving {
        item: item.clone(),
        name: moved.name.into(),
        places,
    })
}

fn has_nothing_to_tell(told: &MovePreview) -> bool {
    let into = told.into.clone();
    *told
        == MovePreview {
            into,
            ..MovePreview::default()
        }
}

pub(super) fn question_of_a_change(
    session: &WorkspaceSession,
    across: &Across,
) -> Option<Question> {
    if !session.is_still_on(&across.branch) {
        return None;
    }
    let tree = session.tree();
    let item = item_in(&tree, across.change.item())?;
    let into = item_in(&tree, across.change.place().into.as_ref()?)?;
    let name = across.change.name_of_the_moved();
    let name = name.map_or(item.name, |name| name.as_str().to_owned());
    Some(Question::TreeAcross {
        name: name.into(),
        group: into.name.into(),
        is_copy: matches!(across.change, Change::Copy { .. }),
        told: Box::new(across.told.clone()),
    })
}

pub(super) fn question_of_a_deletion(
    session: &WorkspaceSession,
    path: &DocPath,
) -> Option<Question> {
    let item = item_in(&session.tree(), path)?;
    Some(Question::DeleteFromTree {
        path: path.clone(),
        name: item.name.into(),
        has_draft: item.has_draft,
        kind: item.kind,
    })
}

impl Desk {
    pub(super) fn obey_tree(
        &mut self,
        command: TreeCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sent = command.clone();
        match command {
            TreeCommand::CreateCollection(name) => self.use_the_name(
                sent,
                window,
                cx,
                move |session| session.create_collection(&name, &Actor::User),
                |_, _, _, _| {},
            ),
            TreeCommand::CreateRequest { into, name } => self.use_the_name(
                sent,
                window,
                cx,
                move |session| session.create_request(&into, &name, &Actor::User),
                |desk, made, window, cx| {
                    desk.obey_request(RequestCommand::Keep(made), window, cx);
                },
            ),
            TreeCommand::CreateFolder { into, name } => self.use_the_name(
                sent,
                window,
                cx,
                move |session| session.create_folder(&into, &name, &Actor::User),
                |_, _, _, _| {},
            ),
            TreeCommand::Rename { path, name } => self.use_the_name(
                sent,
                window,
                cx,
                move |session| session.rename_in_tree(&path, &name, &Actor::User),
                |_, (), _, _| {},
            ),
            TreeCommand::Duplicate { path, name } => self.use_the_name(
                sent,
                window,
                cx,
                move |session| session.duplicate_in_tree(&path, &name, None, &Actor::User),
                |_, _, _, _| {},
            ),
            TreeCommand::AskToDelete(path) => {
                self.ask_about_request(Some(Asked::DeleteFromTree(path)), window, cx);
            }
            TreeCommand::Delete(path) => self.delete_from_the_tree(path, window, cx),
            TreeCommand::DuplicateInto { item, into } => {
                let session = self.session();
                let name = session.and_then(|session| session.free_name_for_a_copy(&item, &into));
                if let Some(name) = name {
                    let place = Place::at_the_end_of(&into);
                    self.move_or_ask(Change::Copy { item, name, place }, window, cx);
                }
            }
            TreeCommand::ConfirmAcross => {
                let asked = self
                    .open
                    .as_mut()
                    .and_then(|open| open.request.asked.take());
                if let Some(Asked::Across(across)) = asked {
                    self.ask_about_request(None, window, cx);
                    let Across {
                        change,
                        told,
                        branch,
                    } = *across;
                    self.move_when_it_is_told(change, branch, Some(told), window, cx);
                }
            }
            TreeCommand::ChooseWhereToMove(path) => {
                self.choose_where_to_move(Some(path), window, cx)
            }
            TreeCommand::LeaveTheMove => self.choose_where_to_move(None, window, cx),
            TreeCommand::Move { item, place } => {
                self.choose_where_to_move(None, window, cx);
                let name = None;
                self.move_or_ask(Change::Move { item, name, place }, window, cx);
            }
            TreeCommand::Step { item, step } => self.step_in_the_tree(item, step, window, cx),
            TreeCommand::UndoMove => self.undo_the_move(window, cx),
            TreeCommand::ForgetTheNote => {
                if let Some(open) = &mut self.open {
                    open.request.tree.fall_silent();
                }
                self.show_requests(window, cx);
            }
        }
    }

    fn change_the_tree<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&WorkspaceSession) -> Result<T, TreeError> + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.in_background(window, cx, change, |desk, changed, window, cx| {
            desk.end_the_change(changed, then, window, cx);
        });
    }

    fn use_the_name<T: Send + 'static>(
        &mut self,
        sent: TreeCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&WorkspaceSession) -> Result<T, TreeError> + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.in_background(window, cx, change, move |desk, changed, window, cx| {
            let screen = desk.shell.read(cx).request.clone();
            screen.update(cx, |screen, cx| match &changed {
                Ok(_) => screen.name_is_used(&sent),
                Err(_) => screen.name_is_refused(&sent, window, cx),
            });
            desk.end_the_change(changed, then, window, cx);
        });
    }

    fn end_the_change<T>(
        &mut self,
        changed: Result<T, TreeError>,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match changed {
            Ok(made) => then(self, made, window, cx),
            Err(error) => self.complain_about_the_tree(error, cx),
        }
        self.show_requests(window, cx);
        self.flush(window, cx);
    }

    fn delete_from_the_tree(&mut self, path: DocPath, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_about_request(None, window, cx);
        let tabs = self.session().map(|session| session.request_menu().tabs);
        let branch = self.open.as_ref().map(|open| open.branch.clone());
        let inside: Vec<_> = (tabs.into_iter().flatten())
            .filter(|tab| tab.path == path || path.holds(&tab.path))
            .filter_map(|tab| Some((branch.clone()?, tab.path)))
            .collect();
        let deleted = path.clone();
        self.change_the_tree(
            window,
            cx,
            move |session| session.delete_in_tree(&path, &Actor::User),
            move |desk, (), _, cx| {
                if let Some(branch) = &branch {
                    let screen = desk.shell.read(cx).request.clone();
                    screen.update(cx, |screen, _| screen.drop_the_texts_in(branch, &deleted));
                }
                if let Some(open) = &mut desk.open {
                    for key in &inside {
                        open.request.forget_the_runs(key);
                    }
                    open.request.tree.fall_silent();
                }
            },
        );
    }

    fn choose_where_to_move(
        &mut self,
        item: Option<DocPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = &mut self.open {
            open.request.tree.moving = item;
        }
        self.show_requests(window, cx);
    }

    fn move_or_ask(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let into = change.place().into.as_ref();
        if into.is_none_or(|into| collection_of(into) == collection_of(change.item())) {
            return self.carry_out(change, &MovePreview::default(), window, cx);
        }
        let Some(branch) = self.open.as_ref().map(|open| open.branch.clone()) else {
            return;
        };
        self.move_when_it_is_told(change, branch, None, window, cx);
    }

    fn move_when_it_is_told(
        &mut self,
        change: Change,
        branch: BranchKey,
        agreed: Option<MovePreview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = change.clone();
        let typed = self.typed_so_far(cx);
        self.in_background(
            window,
            cx,
            move |session| match &asked {
                Change::Move { item, name, place } => {
                    session.preview_move_as(item, name.as_ref(), place)
                }
                Change::Copy { item, name, place } => {
                    session.preview_duplicate(item, name, Some(place))
                }
            },
            move |desk, previewed, window, cx| match previewed {
                _ if !desk.is_still_on(Some(&branch)) => {
                    desk.complain_about_the_tree(SessionError::BranchMoved.into(), cx);
                }
                Ok(told) if has_nothing_to_tell(&told) || agreed.as_ref() == Some(&told) => {
                    desk.carry_out(change, &told, window, cx);
                }
                Ok(told) => {
                    let across = Box::new(Across {
                        change,
                        told,
                        branch,
                    });
                    desk.ask_late(Asked::Across(across), typed, window, cx);
                }
                Err(error) => desk.refuse_the_change(&change, branch, error, cx),
            },
        );
    }

    fn refuse_the_change(
        &self,
        change: &Change,
        branch: BranchKey,
        error: TreeError,
        cx: &mut Context<Self>,
    ) {
        if let (TreeError::NameTaken, Change::Move { item, place, .. }) = (&error, change)
            && let Some(session) = self.open.as_ref().map(|open| open.session.clone())
            && let Some(name) = session.free_name_for_a_move(item, place)
        {
            let label = Msg::TreeMoveAs {
                name: name.as_str().to_owned(),
            };
            let change = Change::Move {
                item: item.clone(),
                name: Some(name),
                place: place.clone(),
            };
            let desk = cx.weak_entity();
            let offer = Offer::new(label, move |window, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    let open = desk.open.as_ref();
                    if !open.is_some_and(|open| Arc::ptr_eq(&open.session, &session)) {
                        return;
                    }
                    if desk.is_still_on(Some(&branch)) {
                        desk.move_or_ask(change.clone(), window, cx);
                    } else {
                        desk.complain_about_the_tree(SessionError::BranchMoved.into(), cx);
                    }
                });
            });
            return self.toast(Toast::Offer(Msg::ToastNameTaken, offer), cx);
        }
        self.complain_about_the_tree(error, cx);
    }

    fn carry_out(
        &mut self,
        change: Change,
        told: &MovePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &self.open else {
            return;
        };
        let (session, branch) = (&open.session, open.branch.clone());
        let tree = session.tree();
        let item = change.item().clone();
        let moved_as = change.name_of_the_moved();
        let name =
            moved_as.map_or_else(|| name_of(session, &item), |name| name.as_str().to_owned());
        let into = change.place().into.clone();
        let group = into
            .as_ref()
            .filter(|into| item.enclosing_group().as_ref() != Some(into))
            .and_then(|into| item_in(&tree, into))
            .map(|into| into.name);
        let asked = change.clone();
        match change {
            Change::Move {
                item,
                name: new,
                place,
            } => {
                let words = match group {
                    Some(group) if told.carried.is_empty() => Msg::TreeMoved { name, group },
                    Some(group) => Msg::TreeMovedWith { name, group },
                    None => Msg::TreeStepped { name },
                };
                self.in_background(
                    window,
                    cx,
                    move |session| match &new {
                        Some(new) => session.move_in_tree_as(&item, new, &place, &Actor::User),
                        None => session.move_in_tree(&item, &place, &Actor::User),
                    },
                    move |desk, moved, window, cx| {
                        match moved {
                            Ok(moved) => {
                                desk.say_the_move(words, moved);
                            }
                            Err(error) => desk.refuse_the_change(&asked, branch, error, cx),
                        }
                        desk.show_requests(window, cx);
                        desk.flush(window, cx);
                    },
                );
            }
            Change::Copy {
                item,
                name: copy,
                place,
            } => {
                let words = Msg::TreeCopied {
                    name,
                    group: group.unwrap_or_default(),
                };
                self.change_the_tree(
                    window,
                    cx,
                    move |session| {
                        session.duplicate_in_tree(&item, &copy, Some(&place), &Actor::User)
                    },
                    |desk, made, _, _| {
                        if let Some(open) = &mut desk.open {
                            open.request.tree.say(words, None);
                            open.request.tree.land_on(made.path);
                        }
                    },
                );
            }
        }
    }

    fn step_in_the_tree(
        &mut self,
        item: DocPath,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else {
            return;
        };
        let name = name_of(session, &item);
        self.change_the_tree(
            window,
            cx,
            move |session| session.step_in_tree(&item, step, &Actor::User),
            move |desk, moved, _, _| {
                desk.say_the_move(Msg::TreeStepped { name }, moved);
            },
        );
    }

    fn say_the_move(&mut self, words: Msg, moved: Moved) {
        if let (Some(open), Some(undo)) = (&mut self.open, moved.undo) {
            open.request
                .tree
                .say(words, Some((undo, moved.path.clone())));
            open.request.tree.land_on(moved.path);
        }
    }

    fn undo_the_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let undo = (self.open.as_mut()).and_then(|open| open.request.tree.undo.take());
        let Some((undo, moved)) = undo else {
            return;
        };
        self.in_background(
            window,
            cx,
            move |session| session.undo_move(&undo, &Actor::User),
            |desk, back, window, cx| {
                let back = match back {
                    Ok(back) => {
                        if let Some(open) = &mut desk.open {
                            open.request.tree.say(Msg::TreeMovedBack, None);
                        }
                        back
                    }
                    Err(error) => {
                        desk.complain_about_the_tree(error, cx);
                        moved
                    }
                };
                if let Some(open) = &mut desk.open {
                    open.request.tree.land_on(back);
                }
                desk.show_requests(window, cx);
                desk.flush(window, cx);
            },
        );
    }
}
