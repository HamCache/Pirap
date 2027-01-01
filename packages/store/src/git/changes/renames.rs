use std::collections::{BTreeMap, BTreeSet, VecDeque};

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
    let gone: Vec<(&Difference, Version)> = differences
        .iter()
        .filter(is_plain)
        .filter(|difference| difference.now.is_none())
        .filter_map(|difference| Some((difference, difference.before?)))
        .collect();
    let new: Vec<(&Difference, Version)> = differences
        .iter()
        .filter(is_plain)
        .filter(|difference| difference.before.is_none())
        .filter_map(|difference| Some((difference, difference.now?)))
        .filter(|(_, version)| !version.mode.is_submodule())
        .collect();
    let mut found = Vec::new();
    let (gone, new) = same_content(gone, new, &mut found, |old| name_of(&old.path));
    let (gone, new) = same_content(gone, new, &mut found, |_| None);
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

type Changed<'a> = Vec<(&'a Difference, Version)>;

fn same_content<'a>(
    gone: Changed<'a>,
    new: Changed<'a>,
    found: &mut Vec<Renamed>,
    also: impl Fn(&'a Difference) -> Option<&'a [u8]>,
) -> (Changed<'a>, Changed<'a>) {
    let mut known: BTreeMap<_, VecDeque<_>> = BTreeMap::new();
    for (old, version) in gone {
        let key = (version.id, kind_of(version), also(old));
        known.entry(key).or_default().push_back((old, version));
    }
    let mut left = new;
    left.retain(|(new, version)| {
        let key = (version.id, kind_of(*version), also(new));
        let Some((old, _)) = known.get_mut(&key).and_then(VecDeque::pop_front) else {
            return true;
        };
        found.push(Renamed {
            from: old.path.clone(),
            to: new.path.clone(),
        });
        false
    });
    let mut gone: Changed<'a> = known.into_values().flatten().collect();
    gone.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    (gone, left)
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
