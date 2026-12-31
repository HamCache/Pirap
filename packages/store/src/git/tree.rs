use std::collections::HashSet;
use std::path::Path;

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

pub(super) fn collect_below(
    tree: &Tree<'_>,
    folder: &Path,
    part: Part,
    found: &mut HashSet<String>,
) -> Result<(), GitError> {
    let mut here = vec![tree.clone()];
    for wanted in names_in(folder) {
        let mut below = Vec::new();
        for tree in &here {
            for entry in tree.iter() {
                let entry = entry.map_err(unreadable(part))?;
                if entry.mode().is_tree() && spelling(entry.filename()) == wanted {
                    below.push(entry.object().map_err(unreadable(part))?.into_tree());
                }
            }
        }
        here = below;
    }
    here.iter()
        .try_for_each(|tree| collect_files(tree, "", part, found))
}

fn collect_files(
    tree: &Tree<'_>,
    above: &str,
    part: Part,
    found: &mut HashSet<String>,
) -> Result<(), GitError> {
    for entry in tree.iter() {
        let entry = entry.map_err(unreadable(part))?;
        let path = format!("{above}{}", spelling(entry.filename()));
        if entry.mode().is_tree() {
            let folder = entry.object().map_err(unreadable(part))?.into_tree();
            collect_files(&folder, &format!("{path}/"), part, found)?;
        } else {
            found.insert(path);
        }
    }
    Ok(())
}

fn find_spelled(
    tree: &Tree<'_>,
    names: &[String],
    part: Part,
) -> Result<Option<ObjectId>, GitError> {
    let Some((name, below)) = names.split_first() else {
        return Ok(None);
    };
    for entry in tree.iter() {
        let entry = entry.map_err(unreadable(part))?;
        if spelling(entry.filename()) != *name {
            continue;
        }
        if below.is_empty() {
            return Ok(Some(entry.object_id()));
        }
        if entry.mode().is_tree() {
            let folder = entry.object().map_err(unreadable(part))?.into_tree();
            if let Some(found) = find_spelled(&folder, below, part)? {
                return Ok(Some(found));
            }
        }
    }
    Ok(None)
}
