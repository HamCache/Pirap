use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher as _};
use pirap_application::ports::WatchError;

use super::documents::Fingerprint;
use super::forward;
use super::own_writes::lock;
use super::worker::Signal;
use crate::regular_file::Links;
use crate::source_file::{SourceFile, SourceRoot};

pub(super) struct SourceFiles {
    workspace: PathBuf,
    known: Mutex<Known>,
    watcher: Mutex<Option<RecommendedWatcher>>,
}

type Known = BTreeMap<PathBuf, Option<Fingerprint>>;

impl SourceFiles {
    pub(super) fn of(workspace: PathBuf) -> Self {
        Self {
            workspace,
            known: Mutex::default(),
            watcher: Mutex::default(),
        }
    }

    pub(super) fn replace(
        &self,
        files: &[PathBuf],
        signals: &Sender<Signal>,
    ) -> Result<(), WatchError> {
        let root = SourceRoot::of(&self.workspace).ok();
        let mut places = BTreeSet::new();
        let mut missing = None;
        for file in files {
            match places_of(file, root.as_ref()) {
                Some(found) => places.extend(found),
                None => missing = missing.or_else(|| Some(file.clone())),
            }
        }
        let mut current = lock(&self.watcher);
        let (watcher, unwatched) = watch(places, signals)?;
        let mut known = lock(&self.known);
        let next = files
            .iter()
            .map(|file| {
                let fingerprint = known
                    .get(file)
                    .copied()
                    .unwrap_or_else(|| read(file, root.as_ref(), None));
                (file.clone(), fingerprint)
            })
            .collect();
        *known = next;
        *current = watcher;
        let _ = signals.send(Signal::Changed);
        match missing.or(unwatched) {
            Some(file) => Err(WatchError::Unwatchable(file)),
            None => Ok(()),
        }
    }

    pub(super) fn clear(&self) {
        *lock(&self.watcher) = None;
    }

    pub(super) fn take_changed(&self) -> Vec<PathBuf> {
        let root = SourceRoot::of(&self.workspace).ok();
        let mut changed = Vec::new();
        for (file, before) in lock(&self.known).iter_mut() {
            let now = read(file, root.as_ref(), before.as_ref());
            let is_same = match (&now, &before) {
                (Some(now), Some(before)) => !now.has_other_content_than(before),
                (None, None) => true,
                (Some(_), None) | (None, Some(_)) => false,
            };
            if !is_same {
                changed.push(file.clone());
            }
            *before = now;
        }
        changed
    }
}

fn read(
    file: &Path,
    root: Option<&SourceRoot>,
    known: Option<&Fingerprint>,
) -> Option<Fingerprint> {
    match root.and_then(|root| root.find(file).ok()) {
        Some(SourceFile::At { path, links }) => Fingerprint::read(&path, known, links),
        Some(SourceFile::LeadsOutside) => None,
        None => Fingerprint::read(file, known, Links::Refuse),
    }
}

fn places_of(file: &Path, root: Option<&SourceRoot>) -> Option<Vec<PathBuf>> {
    let name = file.file_name()?;
    let folder = file.parent()?.canonicalize().ok()?;
    let place = folder.join(name);
    if let Some(root) = root
        && let Ok(SourceFile::LeadsOutside) = root.find(file)
    {
        return Some(root.holds(&folder).then_some(place).into_iter().collect());
    }
    let target = file.canonicalize().ok();
    Some(
        std::iter::once(place)
            .chain(target.filter(|target| target.parent().is_some()))
            .collect(),
    )
}

fn watch(
    places: BTreeSet<PathBuf>,
    signals: &Sender<Signal>,
) -> Result<(Option<RecommendedWatcher>, Option<PathBuf>), WatchError> {
    if places.is_empty() {
        return Ok((None, None));
    }
    let folders: BTreeSet<PathBuf> = places
        .iter()
        .filter_map(|place| place.parent())
        .map(Path::to_owned)
        .collect();
    let handler = forward(signals.clone(), move |path| {
        places.contains(path).then_some(Signal::Changed)
    });
    let mut watcher = RecommendedWatcher::new(handler, Config::default())
        .map_err(|_| WatchError::Unwatchable(PathBuf::new()))?;
    let mut unwatched = None;
    for folder in folders {
        if watcher.watch(&folder, RecursiveMode::NonRecursive).is_err() {
            unwatched = unwatched.or(Some(folder));
        }
    }
    Ok((Some(watcher), unwatched))
}
