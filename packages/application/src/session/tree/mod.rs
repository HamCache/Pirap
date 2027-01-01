mod carry;
mod comparing;
mod edits;
mod example;
mod follow;
mod hosts;
mod kept;
mod moves;
mod names;
mod plan;
mod surroundings;
mod view;

use pirap_domain::{DocKind, DocPath, NameError, VarName};

pub use example::ExampleWords;
pub use follow::MovedItem;
pub(super) use follow::{Moves, MovesSeen};
pub(in crate::session) use kept::KeptTree;
pub use moves::{MoveUndo, Moved};
pub use view::{TreeItem, TreeKind};

use super::{SessionError, State};
use crate::ports::StoreError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TreeError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error("{0} is not in the tree of Collections")]
    NotInTheTree(DocPath),
    #[error("there is already an item with this name in this place")]
    NameTaken,
    #[error("a folder cannot go into itself")]
    IntoItself,
    #[error("a request and a folder are always inside a Collection")]
    OutsideACollection,
    #[error("a Collection is not inside another item")]
    CollectionInsideAnother,
    #[error("the variables refer to each other too many times to follow them all")]
    TooManyVariables,
    #[error("{0} was added after the move, and an undo would leave it without its folder")]
    AddedSince(DocPath),
    #[error("the variable {0} came with the move and another item uses it now")]
    UsedSince(VarName),
    #[error("this actor may not create items")]
    MayNotCreate,
}

impl From<StoreError> for TreeError {
    fn from(error: StoreError) -> Self {
        Self::Session(error.into())
    }
}

impl From<NameError> for TreeError {
    fn from(error: NameError) -> Self {
        Self::Session(error.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub into: Option<DocPath>,
    pub before: Option<DocPath>,
}

impl Place {
    pub fn at_the_end_of(group: &DocPath) -> Self {
        Self {
            into: Some(group.clone()),
            before: None,
        }
    }

    pub fn before(item: &DocPath) -> Self {
        Self {
            into: item.enclosing_group(),
            before: Some(item.clone()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedVariable {
    pub from: VarName,
    pub to: VarName,
    pub is_new_there: bool,
    pub is_secret: bool,
    pub is_on_this_computer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InheritedAuth {
    pub from: Option<DocPath>,
    pub to: Option<DocPath>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MovePreview {
    pub carried: Vec<CarriedVariable>,
    pub into: Option<DocPath>,
    pub decided_by_the_environment: Vec<VarName>,
    pub decided_by_another_environment: Vec<VarName>,
    pub with_an_unsaved_value: Vec<VarName>,
    pub with_another_value_there: Vec<VarName>,
    pub with_a_value_only_there: Vec<VarName>,
    pub auth: Option<InheritedAuth>,
    pub scripts_that_stop: Vec<DocPath>,
    pub scripts_that_start: Vec<DocPath>,
    pub scripts_with_computed_names: Vec<DocPath>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TreeDeletion {
    pub requests: usize,
    pub folders: usize,
    pub drafts: usize,
    pub secrets: usize,
    pub script_values: usize,
    pub keeps_private_files: bool,
}

fn check_is_in_the_tree(path: &DocPath) -> Result<(), TreeError> {
    let is_a_kind_of_the_tree = matches!(
        path.kind(),
        DocKind::Collection | DocKind::Folder | DocKind::Request
    );
    if is_a_kind_of_the_tree && path.is_of_a_collection() {
        Ok(())
    } else {
        Err(TreeError::NotInTheTree(path.clone()))
    }
}

fn check_goes_into(path: &DocPath, into: Option<&DocPath>) -> Result<(), TreeError> {
    let is_a_collection = path.kind() == DocKind::Collection;
    match into {
        None if is_a_collection => Ok(()),
        None => Err(TreeError::OutsideACollection),
        Some(_) if is_a_collection => Err(TreeError::CollectionInsideAnother),
        Some(into) if into == path || path.holds(into) => Err(TreeError::IntoItself),
        Some(into) if into.kind() == DocKind::Request => Err(TreeError::OutsideACollection),
        Some(into) => check_is_in_the_tree(into),
    }
}

impl State {
    fn title_in_the_file(&self, path: &DocPath) -> String {
        let ready = self.ready(path);
        let title = ready.map_or(path.file_stem(), |ready| ready.loaded.document.title(path));
        title.to_owned()
    }
}
