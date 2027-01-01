use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::PathBuf;

use pirap_application::ports::{
    AppStoreError, FileReaders, PackageFiles, PackageStore, StopSwitch, StoreError, UnpackError,
};
use pirap_domain::{
    FormatVersion, LockedPackage, MOST_PACKAGE_BYTES, PackageChecksum, PackageId, PackageLock,
};
use serde::{Deserialize, Serialize};

use crate::app::{AppFolder, InApp};
use crate::disk::if_present;
use crate::folder::WorkspaceFolder;
use crate::format::{current_text, unreadable};
use crate::package_archive;
use crate::regular_file::{self, Links};
use crate::replace::create_private_directory;
use crate::yaml::{self, NotReadable};

const FILE: &str = "packages.lock.yaml";
const ARCHIVES: &str = "packages";

#[derive(Serialize, Deserialize)]
struct LockFile {
    pirap: FormatVersion,
    #[serde(default)]
    packages: BTreeMap<String, LockedInFile>,
}

#[derive(Serialize, Deserialize)]
struct LockedInFile {
    checksum: String,
    size: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    needs: BTreeMap<String, String>,
}

impl LockedInFile {
    fn of(locked: &LockedPackage) -> Self {
        let needs = locked.dependencies.iter();
        Self {
            checksum: locked.checksum.to_string(),
            size: locked.size,
            needs: needs
                .map(|(called, package)| (called.clone(), package.to_string()))
                .collect(),
        }
    }

    fn read(self) -> Option<LockedPackage> {
        let needs = self.needs.into_iter();
        let needs = needs.map(|(called, package)| Some((called, package.parse().ok()?)));
        Some(LockedPackage {
            checksum: self.checksum.parse().ok()?,
            size: self.size,
            dependencies: needs.collect::<Option<_>>()?,
        })
    }
}

fn parsed(bytes: &[u8]) -> Result<PackageLock, StoreError> {
    let read: LockFile =
        yaml::read(current_text(FILE, bytes)?).map_err(|error| unreadable(FILE, error))?;
    let packages = read.packages.into_iter();
    let packages = packages.map(|(package, locked)| {
        let package: PackageId = package.parse().ok()?;
        Some((package, locked.read()?))
    });
    let packages: Option<PackageLock> = packages.collect();
    packages.ok_or_else(|| unreadable(FILE, NotReadable { line: None }))
}

fn written(lock: &PackageLock) -> Result<String, StoreError> {
    let packages = lock.iter();
    yaml::write(&LockFile {
        pirap: FormatVersion::CURRENT,
        packages: packages
            .map(|(package, locked)| (package.to_string(), LockedInFile::of(locked)))
            .collect(),
    })
    .map_err(|error| unreadable(FILE, error))
}

pub(crate) fn load(folder: &WorkspaceFolder) -> Result<PackageLock, StoreError> {
    let bytes = folder.read(FILE)?;
    bytes.map_or_else(|| Ok(PackageLock::default()), |bytes| parsed(&bytes))
}

pub(crate) fn change(
    folder: &WorkspaceFolder,
    change: &dyn Fn(&mut PackageLock),
) -> Result<PackageLock, StoreError> {
    let before = load(folder)?;
    let mut lock = before.clone();
    change(&mut lock);
    if lock != before {
        let text = written(&lock)?;
        folder.replace(FILE, text.as_bytes(), FileReaders::AsTheUserSet)?;
    }
    Ok(lock)
}

impl AppFolder {
    fn archive_file(&self, checksum: &PackageChecksum) -> PathBuf {
        let name = format!("{}.tgz", checksum.hex());
        self.path().join(ARCHIVES).join(name)
    }
}

impl PackageStore for AppFolder {
    fn find(&self, checksum: &PackageChecksum) -> Result<Option<Vec<u8>>, AppStoreError> {
        let file = self.archive_file(checksum);
        let read = regular_file::read_up_to(MOST_PACKAGE_BYTES, &file, Links::Follow);
        let is_another_one = |error: &io::Error| error.kind() == ErrorKind::FileTooLarge;
        let bytes = match read {
            Err(error) if is_another_one(&error) => None,
            read => if_present(read).in_app(&file)?,
        };
        Ok(bytes.filter(|bytes| PackageChecksum::of(bytes) == *checksum))
    }

    fn keep(&self, archive: &[u8]) -> Result<(), AppStoreError> {
        let file = self.archive_file(&PackageChecksum::of(archive));
        let _alone = self.lock()?;
        if let Some(folder) = file.parent() {
            create_private_directory(folder).in_app(folder)?;
        }
        self.replace(&file, archive)
    }

    fn unpack(
        &self,
        archive: &[u8],
        most: u64,
        stop: &StopSwitch,
    ) -> Result<PackageFiles, UnpackError> {
        package_archive::unpack(archive, most, stop)
    }
}
