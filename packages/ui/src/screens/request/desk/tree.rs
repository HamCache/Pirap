use gpui_kit::{Context, SharedString, Window};
use pirap_application::session::{
    MovePreview, MoveUndo, Moved, NewName, Place, Step, TreeError, TreeItem, TreeKind,
    WorkspaceSession,
};
use pirap_domain::{Actor, DocPath};
use pirap_text::Msg;

use super::Asked;
use crate::desk::Desk;
use crate::screens::request::model::{
    Destination, Landing, MoveNote, Moving, Question, RequestCommand, TreeCommand, TreeNotes,
};

#[derive(Clone)]
pub(super) enum Change {
    Move {
        item: DocPath,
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
}

pub(super) struct Across {
    pub change: Change,
    told: MovePreview,
}

#[derive(Default)]
pub(super) struct TreeDesk {
    moving: Option<DocPath>,
    undo: Option<(MoveUndo, DocPath)>,
    said: Option<Msg>,
    times_said: u64,
    landing: Option<Landing>,
}

impl TreeDesk {
    fn say(&mut self, message: Msg, undo: Option<(MoveUndo, DocPath)>) {
        self.said = Some(message);
        self.undo = undo;
        self.times_said += 1;
    }

    fn land_on(&mut self, path: DocPath) {
        let number = self.landing.as_ref().map_or(0, |last| last.number) + 1;
        self.landing = Some(Landing { path, number });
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
                number: self.times_said,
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
    let tree = session.tree();
    let item = item_in(&tree, across.change.item())?;
    let into = item_in(&tree, across.change.place().into.as_ref()?)?;
    Some(Question::TreeAcross {
        name: item.name.into(),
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
        match command {
            TreeCommand::CreateRequest { into, name } => self.change_the_tree(
                window,
                cx,
                move |session| session.create_request(&into, &name, &Actor::User),
                |desk, made, window, cx| {
                    desk.obey_request(RequestCommand::Keep(made), window, cx);
                },
            ),
            TreeCommand::CreateFolder { into, name } => self.change_the_tree(
                window,
                cx,
                move |session| session.create_folder(&into, &name, &Actor::User),
                |_, _, _, _| {},
            ),
            TreeCommand::Rename { path, name } => self.change_the_tree(
                window,
                cx,
                move |session| session.rename_in_tree(&path, &name, &Actor::User),
                |_, (), _, _| {},
            ),
            TreeCommand::Duplicate { path, name } => self.change_the_tree(
                window,
                cx,
                move |session| session.duplicate_in_tree(&path, &name, None, &Actor::User),
                |_, _, _, _| {},
            ),
            TreeCommand::AskToDelete(path) => {
                self.ask_about_request(Some(Asked::DeleteFromTree(path)), window, cx);
            }
            TreeCommand::Delete(path) => self.delete_from_the_tree(path, window, cx),
            TreeCommand::DuplicateInto { item, name, into } => {
                let place = Place::at_the_end_of(&into);
                self.move_or_ask(Change::Copy { item, name, place }, window, cx);
            }
            TreeCommand::ConfirmAcross => {
                let asked = self
                    .open
                    .as_mut()
                    .and_then(|open| open.request.asked.take());
                if let Some(Asked::Across(across)) = asked {
                    self.ask_about_request(None, window, cx);
                    self.carry_out(across.change, &across.told, window, cx);
                }
            }
            TreeCommand::ChooseWhereToMove(path) => {
                self.choose_where_to_move(Some(path), window, cx)
            }
            TreeCommand::LeaveTheMove => self.choose_where_to_move(None, window, cx),
            TreeCommand::Move { item, place } => {
                self.choose_where_to_move(None, window, cx);
                self.move_or_ask(Change::Move { item, place }, window, cx);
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
            match changed {
                Ok(made) => then(desk, made, window, cx),
                Err(error) => desk.complain_about_the_tree(error, cx),
            }
            desk.show_requests(window, cx);
            desk.flush(window, cx);
        });
    }

    fn delete_from_the_tree(&mut self, path: DocPath, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_about_request(None, window, cx);
        let tabs = self.session().map(|session| session.request_menu().tabs);
        let branch = self.open.as_ref().map(|open| open.branch.clone());
        let inside: Vec<_> = (tabs.into_iter().flatten())
            .filter(|tab| tab.path == path || path.holds(&tab.path))
            .filter_map(|tab| Some((branch.clone()?, tab.path)))
            .collect();
        self.change_the_tree(
            window,
            cx,
            move |session| session.delete_in_tree(&path, &Actor::User),
            move |desk, (), _, _| {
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
        let asked = change.clone();
        self.in_background(
            window,
            cx,
            move |session| match &asked {
                Change::Move { item, place } => session.preview_move(item, place),
                Change::Copy { item, name, place } => {
                    session.preview_duplicate(item, name, Some(place))
                }
            },
            |desk, previewed, window, cx| match previewed {
                Ok(told) if has_nothing_to_tell(&told) => {
                    desk.carry_out(change, &told, window, cx);
                }
                Ok(told) => {
                    let across = Box::new(Across { change, told });
                    desk.ask_about_request(Some(Asked::Across(across)), window, cx);
                }
                Err(error) => desk.complain_about_the_tree(error, cx),
            },
        );
    }

    fn carry_out(
        &mut self,
        change: Change,
        told: &MovePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session() else {
            return;
        };
        let tree = session.tree();
        let item = change.item().clone();
        let name = name_of(session, &item);
        let into = change.place().into.clone();
        let group = into
            .as_ref()
            .filter(|into| item.enclosing_group().as_ref() != Some(into))
            .and_then(|into| item_in(&tree, into))
            .map(|into| into.name);
        match change {
            Change::Move { item, place } => {
                let words = match group {
                    Some(group) if told.carried.is_empty() => Msg::TreeMoved { name, group },
                    Some(group) => Msg::TreeMovedWith { name, group },
                    None => Msg::TreeStepped { name },
                };
                self.change_the_tree(
                    window,
                    cx,
                    move |session| session.move_in_tree(&item, &place, &Actor::User),
                    |desk, moved, _, _| desk.say_the_move(words, moved),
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
            |desk, moved, _, _| desk.say_the_move(Msg::TreeStepped { name }, moved),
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
