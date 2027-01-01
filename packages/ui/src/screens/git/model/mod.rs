mod changes;
mod file_rows;

pub use changes::{
    ChangeKind, ChangedFile, ChangedFiles, ChangesView, CommitTrouble, Diff, DiffRow, FileChoice,
    FilePath, GitModel, GitPlace, GitProblem, GitWork, LastCommit, Lines, LooksSecret, OpenedFile,
    SecretPlace, Side, SwitchTrouble, Unfinished,
};
pub use file_rows::{FileRow, Folded, RowKey, RowKind, file_rows, nearest_row, parent_of};
