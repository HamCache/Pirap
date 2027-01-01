use std::collections::BTreeMap;

use pirap_application::ports::{CertificateFiles, CertificatePaths, FileReaders, StoreError};
use pirap_domain::{CertificateId, FormatVersion};
use serde::{Deserialize, Serialize};

use crate::folder::WorkspaceFolder;
use crate::format::{current_text, unreadable};
use crate::yaml;

const LOCAL: &str = ".local";

#[derive(Serialize, Deserialize)]
struct PathsFile {
    pirap: FormatVersion,
    #[serde(default)]
    certificates: BTreeMap<CertificateId, WrittenPaths>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum WrittenPaths {
    Pem { certificate: String, key: String },
    Pfx { file: String },
}

impl From<WrittenPaths> for CertificateFiles {
    fn from(written: WrittenPaths) -> Self {
        match written {
            WrittenPaths::Pem { certificate, key } => Self::Pem { certificate, key },
            WrittenPaths::Pfx { file } => Self::Pfx(file),
        }
    }
}

impl From<CertificateFiles> for WrittenPaths {
    fn from(files: CertificateFiles) -> Self {
        match files {
            CertificateFiles::Pem { certificate, key } => Self::Pem { certificate, key },
            CertificateFiles::Pfx(file) => Self::Pfx { file },
        }
    }
}

pub(crate) fn paths_in(file: &str, bytes: Option<&[u8]>) -> Result<CertificatePaths, StoreError> {
    let Some(bytes) = bytes else {
        return Ok(CertificatePaths::new());
    };
    let read: PathsFile =
        yaml::read(current_text(file, bytes)?).map_err(|error| unreadable(file, error))?;
    let rows = read.certificates.into_iter();
    Ok(rows.map(|(id, written)| (id, written.into())).collect())
}

pub(crate) fn bytes_of(file: &str, paths: &CertificatePaths) -> Result<Vec<u8>, StoreError> {
    let rows = paths.clone().into_iter();
    let text = yaml::write(&PathsFile {
        pirap: FormatVersion::CURRENT,
        certificates: rows.map(|(id, files)| (id, files.into())).collect(),
    });
    let text = text.map_err(|error| unreadable(file, error))?;
    Ok(text.into_bytes())
}

pub(crate) fn load(folder: &WorkspaceFolder, file: &str) -> Result<CertificatePaths, StoreError> {
    paths_in(file, folder.read_private(file)?.as_deref())
}

fn unreadable_copy(file: &str, number: u32) -> String {
    let base = file.strip_suffix(LOCAL).unwrap_or(file);
    format!("{base}.unreadable-{number}{LOCAL}{LOCAL}")
}

pub(crate) fn change(
    folder: &WorkspaceFolder,
    file: &str,
    change: &dyn Fn(&mut CertificatePaths),
) -> Result<CertificatePaths, StoreError> {
    let bytes = folder.read_private(file)?;
    let (before, broken) = match paths_in(file, bytes.as_deref()) {
        Ok(paths) => (paths, None),
        Err(StoreError::Parse { .. }) => (CertificatePaths::new(), bytes),
        Err(error) => return Err(error),
    };
    let mut paths = before.clone();
    change(&mut paths);
    if paths == before {
        return Ok(paths);
    }
    if let Some(bytes) = broken {
        folder.keep_aside(|number| unreadable_copy(file, number), &bytes)?;
    }
    if paths.is_empty() {
        folder.remove(file)?;
        return Ok(paths);
    }
    let bytes = bytes_of(file, &paths)?;
    folder.replace(file, &bytes, FileReaders::OnlyTheOwner)?;
    Ok(paths)
}
