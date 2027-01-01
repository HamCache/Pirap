use gix::ObjectId;
use gix::Repository;
use pirap_application::ports::{FileContent, GitError};
use pirap_domain::{SecretValue, WorkspacePath};

use super::staged::Version;
use super::{Part, unreadable};
use crate::format::Formats;
use crate::yaml;

const MOST_SEARCHED: u64 = 16 * 1024 * 1024;

pub(super) enum Blob {
    Nothing,
    Bytes(Vec<u8>),
    TooLarge(u64),
    Repository,
}

pub(super) fn blob(
    repository: &Repository,
    version: Option<Version>,
    limit: u64,
) -> Result<Blob, GitError> {
    let Some(version) = version else {
        return Ok(Blob::Nothing);
    };
    if version.mode.is_submodule() || version.mode.is_sparse() {
        return Ok(Blob::Repository);
    }
    let size = size_of(repository, version.id)?;
    if size > limit {
        return Ok(Blob::TooLarge(size));
    }
    let blob = repository
        .find_blob(version.id)
        .map_err(unreadable(Part::Commits))?;
    Ok(Blob::Bytes(blob.detach().data))
}

fn size_of(repository: &Repository, id: ObjectId) -> Result<u64, GitError> {
    let header = repository
        .find_header(id)
        .map_err(unreadable(Part::Commits))?;
    Ok(header.size())
}

pub(super) fn to_search(
    repository: &Repository,
    formats: &Formats,
    path: &WorkspacePath,
    version: Option<Version>,
) -> Result<FileContent, GitError> {
    let bytes = match blob(repository, version, MOST_SEARCHED)? {
        Blob::Nothing | Blob::Repository => return Ok(FileContent::Nothing),
        Blob::TooLarge(_) => return Ok(FileContent::TooLarge),
        Blob::Bytes(bytes) => bytes,
    };
    let document = path.document().and_then(|document| {
        let text = yaml::text(&bytes).ok()?;
        let kind = document.kind();
        let text = formats.upgraded(document.as_str(), kind, text).ok()?;
        yaml::read_document(kind, &text).ok().map(Box::new)
    });
    Ok(FileContent::Text {
        text: SecretValue::new(String::from_utf8_lossy(&bytes)),
        document,
    })
}
