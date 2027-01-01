use std::collections::HashMap;
use std::sync::Mutex;
use std::thread::{self, ThreadId};

use pirap_domain::BranchKey;

use super::WorkspaceSession;
use crate::lock;

#[derive(Default)]
pub(super) struct Pressed(Mutex<HashMap<ThreadId, BranchKey>>);

struct Press<'a> {
    pressed: &'a Pressed,
    around: Option<BranchKey>,
}

impl Pressed {
    fn here(&self) -> Option<BranchKey> {
        lock(&self.0).get(&thread::current().id()).cloned()
    }

    fn put(&self, branch: Option<BranchKey>) -> Option<BranchKey> {
        let (mut pressed, here) = (lock(&self.0), thread::current().id());
        match branch {
            Some(branch) => pressed.insert(here, branch),
            None => pressed.remove(&here),
        }
    }
}

impl Drop for Press<'_> {
    fn drop(&mut self) {
        self.pressed.put(self.around.take());
    }
}

impl WorkspaceSession {
    pub fn pressed_on<T>(&self, branch: &BranchKey, work: impl FnOnce(&Self) -> T) -> T {
        let _until_the_work_ends = Press {
            around: self.pressed.put(Some(branch.clone())),
            pressed: &self.pressed,
        };
        work(self)
    }

    pub(super) fn branch_of_the_press(&self) -> BranchKey {
        self.pressed.here().unwrap_or_else(|| self.current_branch())
    }
}
