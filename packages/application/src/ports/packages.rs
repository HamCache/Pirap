use std::collections::BTreeMap;

use pirap_domain::PackageChecksum;

use super::{AppStoreError, StopSwitch};

#[derive(Clone, PartialEq, Eq, Default)]
pub struct PackageFiles(pub BTreeMap<String, Vec<u8>>);

impl PackageFiles {
    pub fn size(&self) -> u64 {
        self.0.values().map(|bytes| bytes.len() as u64).sum()
    }
}

impl std::fmt::Debug for PackageFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UnpackError {
    #[error("the user stopped the script")]
    Stopped,
    #[error("its files are more than {0} bytes")]
    LargerThan(u64),
    #[error("its file {0} would be outside its folder")]
    OutsideItsFolder(String),
    #[error("{0} is a link, and a package is made of files only")]
    NotAFile(String),
    #[error("{0} needs a part that is built for one kind of computer")]
    NeedsANativePart(String),
    #[error("its archive cannot be read")]
    Unreadable,
}

pub trait PackageStore: Send + Sync {
    fn find(&self, checksum: &PackageChecksum) -> Result<Option<Vec<u8>>, AppStoreError>;

    fn keep(&self, archive: &[u8]) -> Result<(), AppStoreError>;

    fn unpack(
        &self,
        archive: &[u8],
        most: u64,
        stop: &StopSwitch,
    ) -> Result<PackageFiles, UnpackError>;
}
