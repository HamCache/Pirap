use std::collections::BTreeSet;

use gix::Repository;
use gix::bstr::BString;
use gix::diff::blob::{Algorithm, Diff, InternedInput, sources::byte_lines};

use super::staged::{Difference, Version};

const MOST_COMPARED: usize = 1_000;
const MOST_BYTES: u64 = 1_000_000;

pub(super) struct Renamed {
    pub from: BString,
    pub to: BString,
}

pub(super) fn renames(repository: &Repository, differences: &[Difference]) -> Vec<Renamed> {
    let is_plain = |difference: &&Difference| !difference.is_conflicted;
    let mut gone: Vec<(&Difference, Version)> = differences
        .iter()
        .filter(is_plain)
        .filter(|difference| difference.now.is_none())
        .filter_map(|difference| Some((difference, difference.before?)))
        .collect();
    let mut new: Vec<(&Difference, Version)> = differences
        .iter()
        .filter(is_plain)
        .filter(|difference| difference.before.is_none())
        .filter_map(|difference| Some((difference, difference.now?)))
        .filter(|(_, version)| !version.mode.is_submodule())
        .collect();
    let mut found = Vec::new();
    new.retain(|(new, version)| {
        let same = |(old, before): &(&Difference, Version)| {
            before.id == version.id && kind_of(*before) == kind_of(*version) && old.path != new.path
        };
        let same_name = gone
            .iter()
            .position(|old| same(old) && name_of(&old.0.path) == name_of(&new.path));
        let Some(at) = same_name.or_else(|| gone.iter().position(same)) else {
            return true;
        };
        found.push(Renamed {
            from: gone.remove(at).0.path.clone(),
            to: new.path.clone(),
        });
        false
    });
    if gone.len() * new.len() > MOST_COMPARED {
        return found;
    }
    let text = |(difference, version): &(&Difference, Version)| {
        let size = repository.find_header(version.id).ok()?.size();
        if !version.is_a_file() || size > MOST_BYTES || size == 0 {
            return None;
        }
        let blob = repository.find_blob(version.id).ok()?.detach();
        Some((difference.path.clone(), blob.data))
    };
    let gone: Vec<_> = gone.iter().filter_map(text).collect();
    let new: Vec<_> = new.iter().filter_map(text).collect();
    let mut likely: Vec<(usize, usize, usize)> = Vec::new();
    for (old, (_, before)) in gone.iter().enumerate() {
        for (at, (_, now)) in new.iter().enumerate() {
            let kept = kept_bytes(before, now);
            let longest = before.len().max(now.len());
            if kept * 2 >= longest {
                likely.push((kept * 1_000 / longest, old, at));
            }
        }
    }
    likely.sort_by(|a, b| b.0.cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let (mut used_old, mut used_new) = (BTreeSet::new(), BTreeSet::new());
    for (_, old, at) in likely {
        if !used_old.contains(&old) && used_new.insert(at) {
            used_old.insert(old);
            found.push(Renamed {
                from: gone[old].0.clone(),
                to: new[at].0.clone(),
            });
        }
    }
    found
}

fn kind_of(version: Version) -> (bool, bool) {
    (version.is_a_file(), version.mode.is_submodule())
}

fn name_of(path: &BString) -> Option<&[u8]> {
    path.rsplit(|byte| *byte == b'/').next()
}

fn kept_bytes(before: &[u8], now: &[u8]) -> usize {
    let input = InternedInput::new(byte_lines(before), byte_lines(now));
    let diff = Diff::compute(Algorithm::Histogram, &input);
    let removed: usize = diff
        .hunks()
        .flat_map(|hunk| hunk.before)
        .filter_map(|line| usize::try_from(line).ok())
        .map(|line| input.interner[input.before[line]].len())
        .sum();
    before.len() - removed
}
