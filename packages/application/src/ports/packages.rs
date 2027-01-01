use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use pirap_domain::{
    PackageChecksum, PackageDependencies, PackageId, PackageName, Registry, RegistryError,
    WrongPackage,
};

use super::{AppStoreError, ScriptPlace, SendError, StopSwitch};

#[derive(Clone, PartialEq, Eq, Default)]
pub struct PackageFiles(pub BTreeMap<String, Vec<u8>>);

impl PackageFiles {
    pub fn size(&self) -> u64 {
        self.0.values().map(|bytes| bytes.len() as u64).sum()
    }
}

impl fmt::Debug for PackageFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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

const NPM: &str = "https://registry.npmjs.org";
const JSR: &str = "https://npm.jsr.io";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageRegistries {
    npm: String,
    jsr: String,
}

impl Default for PackageRegistries {
    fn default() -> Self {
        Self {
            npm: NPM.to_owned(),
            jsr: JSR.to_owned(),
        }
    }
}

impl PackageRegistries {
    #[cfg(feature = "testing")]
    pub fn at(npm: &str, jsr: &str) -> Self {
        Self {
            npm: npm.to_owned(),
            jsr: jsr.to_owned(),
        }
    }

    pub fn address(&self, registry: Registry) -> &str {
        match registry {
            Registry::Npm => &self.npm,
            Registry::Jsr => &self.jsr,
        }
    }
}

#[derive(Clone)]
pub struct PackagePorts {
    pub store: Arc<dyn PackageStore>,
    pub registries: PackageRegistries,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PackageCall {
    pub typed: String,
    pub line: Option<u32>,
}

impl fmt::Debug for PackageCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PackageCall")
            .field("typed", &format_args!("{} bytes", self.typed.len()))
            .field("line", &self.line)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageToDownload {
    pub id: PackageId,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageQuestion {
    pub script: ScriptPlace,
    pub line: Option<u32>,
    pub wanted: PackageId,
    pub packages: Vec<PackageToDownload>,
    pub hosts: BTreeSet<String>,
    pub size: u64,
    pub used: u64,
    pub most: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageProgress {
    pub script: ScriptPlace,
    pub line: Option<u32>,
    pub package: PackageId,
    pub number: usize,
    pub of: usize,
    pub bytes: u64,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedPackage {
    pub files: PackageFiles,
    pub dependencies: PackageDependencies,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedPackages {
    pub wanted: PackageId,
    pub packages: BTreeMap<PackageId, LoadedPackage>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WhyNoPackage {
    #[error("the registry answered {0}")]
    Status(u16),
    #[error("the answer is more than {0} bytes")]
    LongerThan(u64),
    #[error(transparent)]
    NotSent(#[from] SendError),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PackageRefusal {
    #[error("the user stopped the script")]
    Stopped,
    #[error("the name of the package holds a secret")]
    HoldsASecret,
    #[error(transparent)]
    Wrong(#[from] WrongPackage),
    #[error("the user did not allow {0} to be downloaded")]
    Declined(PackageId),
    #[error("only the user may allow {0} to be downloaded")]
    OnlyTheUser(PackageId),
    #[error("the registry has no {0}")]
    NotFound(PackageName),
    #[error(transparent)]
    NotPlanned(#[from] RegistryError),
    #[error("{0} would be downloaded from outside its registry")]
    OutsideItsRegistry(PackageId),
    #[error("{package} did not arrive: {why}")]
    NoAnswer {
        package: PackageName,
        why: WhyNoPackage,
    },
    #[error("the checksum of {package} is not the one that was expected")]
    ChecksumDiffers {
        package: PackageId,
        saved: PackageChecksum,
        received: PackageChecksum,
    },
    #[error("{package} does not fit: packages may take {most} bytes, and {present} are used")]
    TooLarge {
        package: PackageId,
        size: Option<u64>,
        present: u64,
        most: u64,
    },
    #[error("{package} cannot be used: {why}")]
    Unusable {
        package: PackageId,
        why: UnpackError,
    },
    #[error("{0}")]
    Failed(String),
}
