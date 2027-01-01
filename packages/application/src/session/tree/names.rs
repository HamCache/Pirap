use std::collections::{BTreeMap, BTreeSet};

use pirap_domain::{
    DocKind, DocPath, Document, FileStem, PathError, SecretSlot, VarName, clash_key,
};

use super::super::{Entry, NewName, State};
use super::TreeError;
use crate::variables::names_set_secretly_by_scripts;

impl State {
    pub(super) fn check_name_is_free(
        &self,
        kind: DocKind,
        into: Option<&DocPath>,
        name: &str,
        except: Option<&DocPath>,
    ) -> Result<(), TreeError> {
        let wanted = name.to_lowercase();
        let children = self.children_of(into).into_iter();
        let mut beside = children.filter(|path| path.kind() == kind && Some(path) != except);
        if beside.any(|path| self.title_in_the_file(&path).to_lowercase() == wanted) {
            Err(TreeError::NameTaken)
        } else {
            Ok(())
        }
    }

    pub(in crate::session) fn names_beside(&self, item: &DocPath) -> BTreeSet<String> {
        let group = item.enclosing_group();
        let children = self.children_of(group.as_ref()).into_iter();
        let beside = children.filter(|path| path.kind() == item.kind() && path != item);
        beside
            .map(|path| self.title_in_the_file(&path).to_lowercase())
            .collect()
    }

    pub(super) fn free_name_in_both(
        &self,
        item: &DocPath,
        into: Option<&DocPath>,
    ) -> Option<NewName> {
        if !self.documents.contains_key(item) {
            return None;
        }
        let here = item.enclosing_group();
        let is_free = |name: &String| {
            [here.as_ref(), into].into_iter().all(|group| {
                self.check_name_is_free(item.kind(), group, name, None)
                    .is_ok()
            })
        };
        let title = self.title_in_the_file(item);
        let mut numbered = (2_u32..).map(|number| format!("{title} {number}"));
        NewName::parse(&numbered.find(is_free)?).ok()
    }

    pub(super) fn free_name_of_a_copy(&self, item: &DocPath, into: &DocPath) -> Option<NewName> {
        let is_free = |name: &String| {
            self.check_name_is_free(item.kind(), Some(into), name, None)
                .is_ok()
        };
        let title = self.title_of(item);
        let numbered = (2_u32..).map(|number| format!("{title} {number}"));
        let mut names = std::iter::once(title.clone()).chain(numbered);
        NewName::parse(&names.find(is_free)?).ok()
    }

    pub(in crate::session) fn free_path(
        &self,
        kind: DocKind,
        into: Option<&DocPath>,
        stems: impl Iterator<Item = FileStem>,
    ) -> Result<DocPath, TreeError> {
        let taken = self.taken_files();
        for stem in stems {
            let path = match (kind, into) {
                (DocKind::Collection, None) => Ok(DocPath::collection(&stem)),
                (DocKind::Folder, Some(into)) => into.folder_in(&stem),
                (DocKind::Request, Some(into)) => into.request_in(&stem),
                _ => return Err(TreeError::OutsideACollection),
            };
            match path {
                Ok(path) if !taken.contains(&clash_key(own_place(&path))) => return Ok(path),
                Ok(_) | Err(PathError::ReservedStem(_)) => {}
                Err(_) => return Err(TreeError::OutsideACollection),
            }
        }
        unreachable!("numbers never run out before file names do")
    }

    pub(in crate::session) fn taken_files(&self) -> BTreeSet<String> {
        let known = self.documents.keys().chain(self.drafts.keys());
        let known = known.chain(self.values_without_a_document.keys());
        let known = known.map(DocPath::as_str);
        let skipped = self.skipped.iter().map(|skipped| skipped.file.as_str());
        let mut taken = BTreeSet::new();
        for file in known.chain(skipped) {
            let folders = file.match_indices('/').map(|(end, _)| &file[..end]);
            taken.extend(folders.chain(std::iter::once(file)).map(clash_key));
        }
        taken
    }

    pub(super) fn variable_names_in_use(&self) -> BTreeSet<VarName> {
        let mut names = BTreeSet::new();
        let mut add = |document: &Document| {
            let variables = document.variables().iter();
            names.extend(variables.map(|variable| variable.name.clone()));
        };
        let ready = self.documents.values().filter_map(|entry| match entry {
            Entry::Ready(ready) => Some(ready),
            Entry::Broken(_) => None,
        });
        ready.clone().for_each(|ready| add(&ready.loaded.document));
        let drafts = self.drafts.values().chain(self.drafts_elsewhere.values());
        drafts.for_each(|open| add(&open.draft.document));
        let in_files = ready.map(|ready| (&ready.loaded.secrets, &ready.loaded.locals));
        let left = self.values_without_a_document.values();
        let left = left.filter_map(|read| read.as_ref().ok());
        let left = left.map(|private| (&private.secrets, &private.locals));
        for (secrets, locals) in in_files.chain(left) {
            names.extend(secrets.keys().filter_map(SecretSlot::as_variable));
            names.extend(names_set_secretly_by_scripts(secrets));
            names.extend(locals.keys().cloned());
        }
        let labels = self.labels.known();
        let labelled = labels.branches().filter_map(|branch| labels.of(branch));
        names.extend(labelled.flat_map(BTreeMap::values).flatten().cloned());
        names
    }
}

fn own_place(path: &DocPath) -> &str {
    match path.kind() {
        DocKind::Request => path.as_str(),
        _ => {
            let file = path.as_str().rsplit_once('/');
            file.map_or(path.as_str(), |(folder, _)| folder)
        }
    }
}
