use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use gix::hash::Prefix;
use gix::{ObjectId, Repository};

use super::run::Ran;
use super::trace;

const LARGEST_LOG_OF_A_COMMIT: u64 = 1024 * 1024;

pub(super) struct HeadLog {
    file: PathBuf,
    size: u64,
}

struct Step {
    before: ObjectId,
    after: ObjectId,
    what: String,
}

impl HeadLog {
    pub(super) fn from_now_on(repository: &Repository) -> Self {
        let file = repository.git_dir().join("logs/HEAD");
        let size = file.metadata().map_or(0, |log| log.len());
        Self { file, size }
    }

    fn steps(&self) -> Vec<Step> {
        let read = || {
            let mut log = File::open(&self.file)?;
            log.seek(SeekFrom::Start(self.size))?;
            let mut text = Vec::new();
            log.take(LARGEST_LOG_OF_A_COMMIT).read_to_end(&mut text)?;
            std::io::Result::Ok(text)
        };
        let text = read().unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        text.lines().filter_map(Step::parse).collect()
    }

    fn commit_on(&self, head: Option<ObjectId>) -> Option<ObjectId> {
        let first = self.steps().into_iter().next()?;
        let before = (!first.before.is_null()).then_some(first.before);
        let is_a_commit =
            first.what.starts_with("commit: ") || first.what.starts_with("commit (initial): ");
        (is_a_commit && before == head).then_some(first.after)
    }

    pub(super) fn after_amends(&self, commit: ObjectId) -> ObjectId {
        let steps = self.steps().into_iter();
        steps.fold(commit, |commit, step| {
            let is_amended = step.before == commit && step.what.starts_with("commit (amend): ");
            if is_amended { step.after } else { commit }
        })
    }
}

impl Step {
    fn parse(line: &str) -> Option<Self> {
        let (who, what) = line.split_once('\t')?;
        let mut ids = who.split(' ');
        let mut id = || ObjectId::from_hex(ids.next()?.as_bytes()).ok();
        Some(Self {
            before: id()?,
            after: id()?,
            what: what.to_owned(),
        })
    }
}

pub(super) struct Evidence<'a> {
    pub ran: &'a Ran,
    pub trace: &'a Path,
    pub log: &'a HeadLog,
    pub head: Option<ObjectId>,
}

impl Evidence<'_> {
    pub(super) fn commit(&self, repository: &Repository) -> Option<ObjectId> {
        let has_ended_well = !self.ran.was_stopped && self.ran.status.success();
        let told = has_ended_well
            .then(|| self.told_by_git(repository))
            .flatten();
        let logged = || {
            trace::has_come_to_the_post_commit_hook(self.trace)
                .then(|| self.log.commit_on(self.head))
                .flatten()
        };
        told.or_else(logged)
    }

    pub(super) fn is_a_refusal(&self) -> bool {
        let has_failed = self.ran.status.code().is_some_and(|code| code != 0);
        let says_it_is_made = || self.ran.readable().contains("repository has been updated");
        has_failed && !self.ran.was_stopped && !says_it_is_made()
    }

    fn told_by_git(&self, repository: &Repository) -> Option<ObjectId> {
        let output = self.ran.readable();
        let ids = output
            .lines()
            .filter_map(printed_id)
            .filter_map(|id| Prefix::from_hex(id).ok())
            .filter_map(|id| repository.objects.lookup_prefix(id, None).ok()??.ok());
        ids.filter(|id| repository.find_commit(*id).is_ok()).last()
    }
}

fn printed_id(line: &str) -> Option<&str> {
    let (place, _) = line.strip_prefix('[')?.split_once("] ")?;
    place.rsplit(' ').next().filter(|id| id.len() >= 4)
}
