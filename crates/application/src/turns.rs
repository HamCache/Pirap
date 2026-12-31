use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};

use crate::lock;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Turn {
    Work(PathBuf),
    Switch(PathBuf),
}

impl Turn {
    fn is_in_the_way_of(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Work(_), Self::Work(_)) => false,
            (Self::Work(root), Self::Switch(worktree))
            | (Self::Switch(worktree), Self::Work(root)) => root.starts_with(worktree),
            (Self::Switch(one), Self::Switch(two)) => one.starts_with(two) || two.starts_with(one),
        }
    }
}

#[derive(Default)]
pub(crate) struct Turns {
    taken: Mutex<Vec<Turn>>,
    ended: Condvar,
}

pub(crate) struct Taken<'a> {
    turns: &'a Turns,
    turn: Turn,
}

impl Turns {
    pub fn work_in(&self, root: &Path) -> Taken<'_> {
        self.take(Turn::Work(root.to_owned()))
    }

    pub fn switch_files_of(&self, worktree: &Path) -> Taken<'_> {
        self.take(Turn::Switch(worktree.to_owned()))
    }

    pub fn try_to_work_in(&self, root: &Path) -> Option<Taken<'_>> {
        let turn = Turn::Work(root.to_owned());
        let mut taken = lock(&self.taken);
        if taken.iter().any(|other| other.is_in_the_way_of(&turn)) {
            return None;
        }
        taken.push(turn.clone());
        Some(Taken { turns: self, turn })
    }

    fn take(&self, turn: Turn) -> Taken<'_> {
        let mut taken = lock(&self.taken);
        while taken.iter().any(|other| other.is_in_the_way_of(&turn)) {
            taken = self
                .ended
                .wait(taken)
                .unwrap_or_else(PoisonError::into_inner);
        }
        taken.push(turn.clone());
        Taken { turns: self, turn }
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        let mut taken = lock(&self.turns.taken);
        if let Some(at) = taken.iter().position(|turn| *turn == self.turn) {
            taken.swap_remove(at);
        }
        self.turns.ended.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_switch_around_the_folder_is_in_the_way() {
        let work = |root: &str| Turn::Work(root.into());
        let switch = |worktree: &str| Turn::Switch(worktree.into());
        for (one, two, is_in_the_way) in [
            (work("/a"), work("/a"), false),
            (work("/a/shop"), switch("/a"), true),
            (work("/a"), switch("/a"), true),
            (work("/a"), switch("/a/inner"), false),
            (work("/ab"), switch("/a"), false),
            (switch("/a"), switch("/a/inner"), true),
            (switch("/a"), switch("/b"), false),
        ] {
            assert_eq!(one.is_in_the_way_of(&two), is_in_the_way, "{one:?} {two:?}");
            assert_eq!(two.is_in_the_way_of(&one), is_in_the_way, "{one:?} {two:?}");
        }
    }

    #[test]
    fn a_turn_ends_with_its_guard() {
        let turns = Turns::default();
        let switch = turns.switch_files_of(Path::new("/a"));
        assert!(turns.try_to_work_in(Path::new("/a/shop")).is_none());
        assert!(turns.try_to_work_in(Path::new("/b")).is_some());
        drop(switch);
        let one = turns.try_to_work_in(Path::new("/a/shop"));
        let two = turns.try_to_work_in(Path::new("/a/shop"));
        assert!(one.is_some() && two.is_some());
        drop(one);
        assert_eq!(lock(&turns.taken).len(), 1);
    }
}
