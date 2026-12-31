use gix::attrs::StateRef;
use gix::bstr::{BStr, ByteSlice};
use gix::index::State;
use gix::index::entry::Mode;
use gix::worktree::stack::state::attributes::Source;
use gix::{AttributeStack, Repository};
use pirap_application::ports::GitError;
use pirap_domain::CannotConvert;

use super::place::path_of;
use super::user_config::Drivers;
use super::{Part, unreadable};

pub(super) enum ForGit {
    Bytes(Vec<u8>),
    NeedsFilter(String),
    CannotConvert(CannotConvert),
}

pub(super) struct Filters<'a> {
    repository: &'a Repository,
    index: &'a State,
    drivers: &'a Drivers,
    attributes: AttributeStack<'a>,
    pipeline: gix::filter::plumbing::Pipeline,
}

impl<'a> Filters<'a> {
    pub(super) fn of(
        repository: &'a Repository,
        index: &'a State,
        drivers: &'a Drivers,
    ) -> Result<Self, GitError> {
        let attributes = repository
            .attributes_only(index, Source::WorktreeThenIdMapping)
            .map_err(unreadable(Part::Attributes))?;
        let (pipeline, _) = repository
            .filter_pipeline(None)
            .map_err(unreadable(Part::Attributes))?;
        let (mut pipeline, _) = pipeline.into_parts();
        pipeline.options_mut().drivers.clear();
        Ok(Self {
            repository,
            index,
            drivers,
            attributes,
            pipeline,
        })
    }

    pub(super) fn filter_of(&mut self, path: &BStr) -> Result<Option<String>, GitError> {
        let filter = self.attribute("filter", path)?;
        Ok(filter.filter(|filter| self.drivers.clean(self.repository, filter)))
    }

    fn attribute(&mut self, name: &str, path: &BStr) -> Result<Option<String>, GitError> {
        let mut found = self.attributes.selected_attribute_matches([name]);
        let at_path = self
            .attributes
            .at_entry(path, Some(Mode::FILE))
            .map_err(unreadable(Part::Attributes))?;
        at_path.matching_attributes(&mut found);
        let mut selected = found.iter_selected();
        Ok(selected.find_map(|found| match found.assignment.state {
            StateRef::Value(name) => Some(name.as_bstr().to_str_lossy().into_owned()),
            StateRef::Set | StateRef::Unset | StateRef::Unspecified => None,
        }))
    }

    pub(super) fn for_git(&mut self, path: &BStr, bytes: Vec<u8>) -> Result<ForGit, GitError> {
        if let Some(filter) = self.filter_of(path)? {
            return Ok(ForGit::NeedsFilter(filter));
        }
        let at_path = self
            .attributes
            .at_entry(path, Some(Mode::FILE))
            .map_err(unreadable(Part::Attributes))?;
        let converted = self
            .pipeline
            .convert_to_git(
                bytes.as_slice(),
                path_of(path),
                &mut |_, found| {
                    at_path.matching_attributes(found);
                },
                &mut |buffer| {
                    let entry = self.index.entry_by_path(path);
                    let blob = entry.and_then(|entry| self.repository.find_blob(entry.id).ok());
                    Ok(blob.map(|blob| buffer.extend_from_slice(&blob.data)))
                },
            )
            .map(|converted| converted.as_bytes().map(<[u8]>::to_vec));
        let Ok(converted) = converted else {
            let encoding = self.attribute("working-tree-encoding", path)?;
            let reason = encoding.map_or(CannotConvert::LineEnds, CannotConvert::Encoding);
            return Ok(ForGit::CannotConvert(reason));
        };
        Ok(ForGit::Bytes(converted.unwrap_or(bytes)))
    }
}
