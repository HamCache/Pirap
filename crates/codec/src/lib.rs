#![forbid(unsafe_code)]

mod export;
mod import;

use std::path::Path;

use pirap_application::ports::EnvironmentFiles;
use pirap_domain::ImportKind;
use pirap_domain::env_file::{
    ExportFormat, ExportRow, ExportedFile, ImportError, ImportedFile, SecretsInExport,
};

pub use import::MAX_IMPORT_BYTES;

#[derive(Debug, Clone, Copy, Default)]
pub struct EnvironmentCodec;

impl EnvironmentFiles for EnvironmentCodec {
    fn kind_of(&self, path: &Path) -> Option<ImportKind> {
        import::kind_of(path)
    }

    fn import(
        &self,
        kind: &ImportKind,
        path: &Path,
        text: &str,
    ) -> Result<ImportedFile, ImportError> {
        import::import(kind, path, text)
    }

    fn export(
        &self,
        format: ExportFormat,
        environment_name: &str,
        rows: &[ExportRow],
        secrets: SecretsInExport,
    ) -> ExportedFile {
        export::export(format, environment_name, rows, secrets)
    }
}
