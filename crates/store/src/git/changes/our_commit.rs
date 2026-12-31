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

    fn commit_on(&self, head: Option<ObjectId>, oldest: Option<ObjectId>) -> Option<ObjectId> {
        let steps = self.steps().into_iter();
        let commits = steps.filter(|step| {
            let before = (!step.before.is_null()).then_some(step.before);
            let is_a_commit =
                step.what.starts_with("commit: ") || step.what.starts_with("commit (initial): ");
            is_a_commit && before == head
        });
        let commits: Vec<ObjectId> = commits.map(|step| step.after).collect();
        let still_there = oldest.filter(|oldest| commits.contains(oldest));
        still_there.or(commits.last().copied())
    }

    pub(super) fn is_not_kept(&self) -> bool {
        self.steps().is_empty()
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
    pub oldest: Option<ObjectId>,
}

impl Evidence<'_> {
    pub(super) fn commit(&self, repository: &Repository) -> Option<ObjectId> {
        let has_ended_well = !self.ran.was_stopped && self.ran.status.success();
        let told = has_ended_well
            .then(|| self.told_by_git(repository))
            .flatten();
        let logged = || {
            trace::has_come_to_the_hook(self.trace, "post-commit")
                .then(|| self.log.commit_on(self.head, self.oldest))
                .flatten()
        };
        told.or_else(logged)
    }

    pub(super) fn is_a_refusal(&self) -> bool {
        let has_failed = self.ran.status.code().is_some_and(|code| code != 0);
        let says_it_is_made = || self.ran.readable().contains("repository has been updated");
        let has_refused = has_failed && !self.ran.was_stopped && !says_it_is_made();
        has_refused || trace::a_hook_has_not_let_it_pass(self.trace)
    }

    fn told_by_git(&self, repository: &Repository) -> Option<ObjectId> {
        let lines = self.ran.lines_in_brackets().iter();
        let ids = lines
            .filter_map(|line| printed_id(line))
            .filter_map(|id| Prefix::from_hex(id).ok())
            .filter_map(|id| repository.objects.lookup_prefix(id, None).ok()??.ok());
        ids.filter(|id| repository.find_commit(*id).is_ok()).last()
    }
}

pub(super) fn has_the_same_author(repository: &Repository, a: ObjectId, b: ObjectId) -> bool {
    let author = |commit: ObjectId| {
        let commit = repository.find_commit(commit).ok()?;
        let author = commit.author().ok()?;
        Some((
            author.name.to_owned(),
            author.email.to_owned(),
            author.time.to_owned(),
        ))
    };
    author(a).is_some_and(|a| author(b) == Some(a))
}

fn printed_id(line: &str) -> Option<&str> {
    let (place, _) = line.strip_prefix('[')?.split_once("] ")?;
    place.rsplit(' ').next().filter(|id| id.len() >= 4)
}
