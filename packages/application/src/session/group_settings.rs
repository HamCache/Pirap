use std::path::{Path, PathBuf};

use pirap_domain::{
    Carried, CertificateId, CertificateKind, CertificateOfARow, CertificateRow, DocPath,
    SecretValue,
};

use super::{SessionError, WorkspaceSession};
use crate::ports::{Certificate, CertificateFiles, CertificatePaths, ExternalFileError};
use crate::sending::{FileUse, FilesHere, RowCertificate, SendProblem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificatePart {
    Certificate,
    Key,
    Pfx,
}

fn with_a_part(
    before: Option<CertificateFiles>,
    part: CertificatePart,
    chosen: String,
) -> CertificateFiles {
    let (certificate, key) = match before {
        Some(CertificateFiles::Pem { certificate, key }) => (certificate, key),
        Some(CertificateFiles::Pfx(_)) | None => Default::default(),
    };
    match part {
        CertificatePart::Certificate => CertificateFiles::Pem {
            certificate: chosen,
            key,
        },
        CertificatePart::Key => CertificateFiles::Pem {
            certificate,
            key: chosen,
        },
        CertificatePart::Pfx => CertificateFiles::Pfx(chosen),
    }
}

fn files_of<'a>(paths: &'a CertificatePaths, row: &CertificateRow) -> Option<&'a CertificateFiles> {
    paths.get(&row.id).filter(|files| match files {
        CertificateFiles::Pem { .. } => row.kind == CertificateKind::Pem,
        CertificateFiles::Pfx(_) => row.kind == CertificateKind::Pfx,
    })
}

impl WorkspaceSession {
    pub fn choose_certificate_file(
        &self,
        collection: &DocPath,
        row: &CertificateId,
        part: CertificatePart,
        file: &Path,
    ) -> Result<(), SessionError> {
        let written = self.choose_file(FileUse::Certificate, file)?;
        let change = |paths: &mut CertificatePaths| {
            let before = paths.remove(row);
            paths.insert(row.clone(), with_a_part(before, part, written.clone()));
        };
        self.documents.change_certificates(collection, &change)?;
        Ok(())
    }

    fn files_of_a_row(
        &self,
        files: &CertificateFiles,
    ) -> Result<(Certificate, String), SendProblem> {
        let real = |file: &str| self.chosen_file(FileUse::Certificate, file);
        let passphrase = SecretValue::new("");
        Ok(match files {
            CertificateFiles::Pem { certificate, key } => {
                let files = Certificate::Pem {
                    certificate: real(certificate)?,
                    key: real(key)?,
                    passphrase,
                };
                (files, certificate.clone())
            }
            CertificateFiles::Pfx(file) => {
                let files = Certificate::Pfx {
                    file: real(file)?,
                    passphrase,
                };
                (files, file.clone())
            }
        })
    }
}

fn main_file(certificate: &Certificate) -> String {
    let (Certificate::Pem {
        certificate: file, ..
    }
    | Certificate::Pfx { file, .. }) = certificate;
    file.to_string_lossy().into_owned()
}

impl FilesHere for WorkspaceSession {
    fn chosen(&self, purpose: FileUse, file: &str) -> Result<PathBuf, SendProblem> {
        self.chosen_file(purpose, file)
    }

    fn of_a_row(
        &self,
        collection: &DocPath,
        row: &CertificateRow,
    ) -> Result<RowCertificate, SendProblem> {
        let missing = || SendProblem::NoCertificateFiles {
            collection: collection.clone(),
            host: row.host.trim().to_owned(),
        };
        let paths = self.documents.load_certificates(collection);
        let paths = paths.map_err(SessionError::from)?;
        let files = files_of(&paths, row).ok_or_else(missing)?;
        let (certificate, written) =
            self.files_of_a_row(files)
                .map_err(|problem| match problem {
                    SendProblem::FileNotChosen(_)
                    | SendProblem::ExternalFile(ExternalFileError::NotFound(_)) => missing(),
                    problem => problem,
                })?;
        let carried = Carried::Certificate {
            document: collection.clone(),
            row: Some(CertificateOfARow {
                id: row.id.clone(),
                host: row.host.trim().to_ascii_lowercase(),
            }),
            file: main_file(&certificate),
            written,
            is_elsewhere: false,
        };
        Ok(RowCertificate {
            certificate,
            carried: carried.seen_from(&self.folder),
        })
    }
}

pub(super) struct OnlyRows<'a>(pub &'a WorkspaceSession);

impl FilesHere for OnlyRows<'_> {
    fn chosen(&self, _: FileUse, file: &str) -> Result<PathBuf, SendProblem> {
        Err(SendProblem::FileNotChosen(PathBuf::from(file)))
    }

    fn of_a_row(
        &self,
        collection: &DocPath,
        row: &CertificateRow,
    ) -> Result<RowCertificate, SendProblem> {
        self.0.of_a_row(collection, row)
    }
}
