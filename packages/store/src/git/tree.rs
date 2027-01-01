use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use gix::bstr::ByteSlice;
use gix::{ObjectId, Tree};
use pirap_application::ports::GitError;

use super::privacy::spelling;
use super::{Part, unreadable};

pub(super) fn find(tree: &Tree<'_>, file: &Path, part: Part) -> Result<Option<ObjectId>, GitError> {
    if let Some(entry) = tree.lookup_entry_by_path(file).map_err(unreadable(part))? {
        return Ok(Some(entry.object_id()));
    }
    find_spelled(tree, &names_in(file), part)
}

fn names_in(file: &Path) -> Vec<String> {
    let names = file.iter();
    names
        .map(|name| spelling(name.as_encoded_bytes().as_bstr()))
        .collect()
}

struct Wanted<'tree, 'name> {
    trees: Vec<Tree<'tree>>,
    files: Vec<(usize, &'name [String])>,
}

pub(super) fn which_are_there(
    trees: Vec<Tree<'_>>,
    files: &[PathBuf],
    part: Part,
) -> Result<BTreeSet<usize>, GitError> {
    let names: Vec<Vec<String>> = files.iter().map(|file| names_in(file)).collect();
    let all = names.iter().map(Vec::as_slice).enumerate();
    let mut waiting = vec![Wanted {
        trees,
        files: all.collect(),
    }];
    let mut found = BTreeSet::new();
    while let Some(Wanted { trees, files }) = waiting.pop() {
        let mut by_name: HashMap<&str, Vec<(usize, &[String])>> = HashMap::new();
        for (file, names) in files {
            if let Some((name, below)) = names.split_first() {
                by_name.entry(name).or_default().push((file, below));
            }
        }
        let mut folders: HashMap<&str, BTreeMap<ObjectId, Tree<'_>>> = HashMap::new();
        for tree in &trees {
            for entry in tree.iter() {
                let entry = entry.map_err(unreadable(part))?;
                let spelled = spelling(entry.filename());
                let Some((name, files)) = by_name.get_key_value(spelled.as_str()) else {
                    continue;
                };
                if entry.mode().is_tree() {
                    let below = folders.entry(name).or_default();
                    if let Entry::Vacant(place) = below.entry(entry.object_id()) {
                        place.insert(entry.object().map_err(unreadable(part))?.into_tree());
                    }
                } else {
                    let here = files.iter().filter(|(_, below)| below.is_empty());
                    found.extend(here.map(|(file, _)| *file));
                }
            }
        }
        for (name, trees) in folders {
            let files = by_name.remove(name).unwrap_or_default();
            waiting.push(Wanted {
                trees: trees.into_values().collect(),
                files,
            });
        }
    }
    Ok(found)
}

fn find_spelled(
    tree: &Tree<'_>,
    names: &[String],
    part: Part,
) -> Result<Option<ObjectId>, GitError> {
    let Some((file, folders)) = names.split_last() else {
        return Ok(None);
    };
    let mut trees = vec![tree.clone()];
    for folder in folders {
        let mut seen = HashSet::new();
        let mut below = Vec::new();
        for tree in &trees {
            for entry in tree.iter() {
                let entry = entry.map_err(unreadable(part))?;
                let is_wanted = entry.mode().is_tree() && spelling(entry.filename()) == *folder;
                if is_wanted && seen.insert(entry.object_id()) {
                    below.push(entry.object().map_err(unreadable(part))?.into_tree());
                }
            }
        }
        trees = below;
    }
    for tree in &trees {
        for entry in tree.iter() {
            let entry = entry.map_err(unreadable(part))?;
            if spelling(entry.filename()) == *file {
                return Ok(Some(entry.object_id()));
            }
        }
    }
    Ok(None)
}
