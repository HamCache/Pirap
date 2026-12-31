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
    let names: Vec<String> = file
        .iter()
        .map(|name| spelling(name.as_encoded_bytes().as_bstr()))
        .collect();
    find_spelled(tree, &names, part)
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
