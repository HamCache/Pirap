use std::path::Path;

use pirap_domain::ImportKind;
use pirap_domain::env_file::{
    ExportFormat, ExportRow, ExportedFile, ImportError, ImportedFile, SecretsInExport,
};

pub trait EnvironmentFiles: Send + Sync {
    fn kind_of(&self, path: &Path) -> Option<ImportKind>;

    fn import(
        &self,
        kind: &ImportKind,
        path: &Path,
        text: &str,
    ) -> Result<ImportedFile, ImportError>;

    fn export(
        &self,
        format: ExportFormat,
        environment_name: &str,
        rows: &[ExportRow],
        secrets: SecretsInExport,
    ) -> ExportedFile;
}
