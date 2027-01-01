use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use sha2::{Digest, Sha512};

use crate::base64url;
use crate::package_version::PackageVersion;

pub const MOST_PACKAGE_BYTES: u64 = 50_000_000;

const LONGEST_NAME: usize = 214;
const EXAMPLE_VERSION: &str = "1.2.3";
const SCOPE_OF_JSR_IN_NPM: &str = "@jsr/";
const KIND_OF_CHECKSUM: &str = "sha512-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Registry {
    Npm,
    Jsr,
}

impl Registry {
    fn prefix(self) -> &'static str {
        match self {
            Self::Npm => "npm:",
            Self::Jsr => "jsr:",
        }
    }

    fn apart_from_its_prefix(text: &str) -> Option<(Self, &str)> {
        [Self::Npm, Self::Jsr]
            .into_iter()
            .find_map(|registry| Some((registry, text.strip_prefix(registry.prefix())?)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageName {
    registry: Registry,
    name: String,
}

fn is_a_plain_part(part: &str) -> bool {
    !part.is_empty()
        && !part.starts_with(['.', '_'])
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

impl PackageName {
    fn new(registry: Registry, name: &str) -> Option<Self> {
        let is_plain = match name.strip_prefix('@') {
            Some(scoped) => scoped
                .split_once('/')
                .is_some_and(|(scope, name)| is_a_plain_part(scope) && is_a_plain_part(name)),
            None => registry == Registry::Npm && is_a_plain_part(name),
        };
        (is_plain && name.len() <= LONGEST_NAME).then(|| Self {
            registry,
            name: name.to_owned(),
        })
    }

    pub fn in_npm(name: &str) -> Option<Self> {
        let of_jsr = name
            .strip_prefix(SCOPE_OF_JSR_IN_NPM)
            .and_then(|name| name.split_once("__"));
        match of_jsr {
            Some((scope, name)) => Self::new(Registry::Jsr, &format!("@{scope}/{name}")),
            None => Self::new(Registry::Npm, name),
        }
    }

    pub fn registry(&self) -> Registry {
        self.registry
    }

    pub fn as_str(&self) -> &str {
        &self.name
    }

    pub fn for_npm(&self) -> String {
        match self.registry {
            Registry::Npm => self.name.clone(),
            Registry::Jsr => {
                let name = self.name.trim_start_matches('@').replacen('/', "__", 1);
                format!("{SCOPE_OF_JSR_IN_NPM}{name}")
            }
        }
    }
}

impl fmt::Display for PackageName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.registry.prefix(), self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageId {
    pub name: PackageName,
    pub version: PackageVersion,
}

impl fmt::Display for PackageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.name, self.version)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WrongPackage {
    #[error("{typed} has no exact version, write it like {example}")]
    NoExactVersion { typed: String, example: String },
    #[error("{0} is a package of a Postman team, and only Postman can read it")]
    OfATeam(String),
    #[error(
        "{0} is not the name of a package, write it like npm:name@1.2.3 or jsr:@scope/name@1.2.3"
    )]
    NotAPackage(String),
}

fn apart_from_its_version(text: &str) -> (&str, Option<&str>) {
    let after_the_scope = text.find('/').unwrap_or_default();
    match text[after_the_scope..].find('@') {
        Some(at) if after_the_scope + at > 0 => {
            let at = after_the_scope + at;
            (&text[..at], Some(&text[at + 1..]))
        }
        Some(_) | None => (text, None),
    }
}

impl FromStr for PackageId {
    type Err = WrongPackage;

    fn from_str(text: &str) -> Result<Self, WrongPackage> {
        let not_a_package = || WrongPackage::NotAPackage(text.to_owned());
        let Some((registry, rest)) = Registry::apart_from_its_prefix(text) else {
            return Err(if text.starts_with('@') {
                WrongPackage::OfATeam(text.to_owned())
            } else {
                not_a_package()
            });
        };
        let (name, version) = apart_from_its_version(rest);
        let name = PackageName::new(registry, name).ok_or_else(not_a_package)?;
        let typed = version.unwrap_or_default();
        typed
            .parse()
            .map(|version| Self {
                name: name.clone(),
                version,
            })
            .map_err(|_| WrongPackage::NoExactVersion {
                typed: text.to_owned(),
                example: format!("{name}@{}", version_inside(typed)),
            })
    }
}

fn version_inside(typed: &str) -> &str {
    let inside = typed.trim_start_matches(['^', '~', '=', '>', '<', 'v', ' ']);
    if inside.parse::<PackageVersion>().is_ok() {
        inside
    } else {
        EXAMPLE_VERSION
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageChecksum(Box<[u8; 64]>);

impl PackageChecksum {
    pub fn of(bytes: &[u8]) -> Self {
        Self(Box::new(Sha512::digest(bytes).into()))
    }

    pub fn hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a checksum of a package is a SHA-512 that starts with sha512-")]
pub struct ChecksumError;

impl FromStr for PackageChecksum {
    type Err = ChecksumError;

    fn from_str(text: &str) -> Result<Self, ChecksumError> {
        let digits = text
            .split_whitespace()
            .find_map(|one| one.strip_prefix(KIND_OF_CHECKSUM))
            .filter(|digits| !digits.contains(['-', '_']))
            .map(|digits| digits.replace('+', "-").replace('/', "_"));
        digits
            .and_then(|digits| base64url::decode(&digits)?.try_into().ok())
            .map(|bytes| Self(Box::new(bytes)))
            .ok_or(ChecksumError)
    }
}

impl fmt::Display for PackageChecksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = base64url::encode(&*self.0);
        let digits = digits.replace('-', "+").replace('_', "/");
        write!(f, "{KIND_OF_CHECKSUM}{digits}==")
    }
}

impl fmt::Debug for PackageChecksum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PackageChecksum({self})")
    }
}

pub type PackageDependencies = BTreeMap<String, PackageId>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedPackage {
    pub checksum: PackageChecksum,
    pub size: u64,
    pub dependencies: PackageDependencies,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackageLock(BTreeMap<PackageId, LockedPackage>);

impl PackageLock {
    pub fn get(&self, package: &PackageId) -> Option<&LockedPackage> {
        self.0.get(package)
    }

    pub fn add(&mut self, package: PackageId, locked: LockedPackage) {
        self.0.insert(package, locked);
    }

    pub fn iter(&self) -> impl Iterator<Item = (&PackageId, &LockedPackage)> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn size(&self) -> u64 {
        let sizes = self.0.values().map(|locked| locked.size);
        sizes.fold(0, u64::saturating_add)
    }

    pub fn with_all_it_needs(&self, package: &PackageId) -> Option<Self> {
        let mut found = Self::default();
        let mut waiting = BTreeSet::from([package]);
        while let Some(next) = waiting.pop_first() {
            let locked = self.get(next)?;
            found.add(next.clone(), locked.clone());
            let needed = locked.dependencies.values();
            waiting.extend(needed.filter(|needed| found.get(needed).is_none()));
        }
        Some(found)
    }
}

impl FromIterator<(PackageId, LockedPackage)> for PackageLock {
    fn from_iter<T: IntoIterator<Item = (PackageId, LockedPackage)>>(packages: T) -> Self {
        Self(packages.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> PackageId {
        text.parse().unwrap()
    }

    fn locked(size: u64, needs: &[&str]) -> LockedPackage {
        let needs = needs.iter().map(|one| {
            let one = id(one);
            (one.name.as_str().to_owned(), one)
        });
        LockedPackage {
            checksum: PackageChecksum::of(b"abc"),
            size,
            dependencies: needs.collect(),
        }
    }

    #[test]
    fn a_package_has_a_registry_a_name_and_an_exact_version() {
        for (typed, registry, name, in_npm) in [
            ("npm:ajv@8.17.1", Registry::Npm, "ajv", "ajv"),
            ("npm:@a/b.c@1.0.0-rc.1", Registry::Npm, "@a/b.c", "@a/b.c"),
            (
                "npm:JSONStream@1.3.5",
                Registry::Npm,
                "JSONStream",
                "JSONStream",
            ),
            (
                "jsr:@std/path@1.0.8",
                Registry::Jsr,
                "@std/path",
                "@jsr/std__path",
            ),
        ] {
            let read = id(typed);
            assert_eq!(read.to_string(), typed);
            assert_eq!(read.name.registry(), registry);
            assert_eq!(read.name.as_str(), name);
            assert_eq!(read.name.for_npm(), in_npm);
            assert_eq!(PackageName::in_npm(in_npm), Some(read.name));
        }
    }

    #[test]
    fn a_range_or_no_version_is_refused_with_an_example() {
        for (typed, example) in [
            ("npm:ajv-formats", "npm:ajv-formats@1.2.3"),
            ("npm:ajv-formats@", "npm:ajv-formats@1.2.3"),
            ("npm:ajv-formats@^3.0.1", "npm:ajv-formats@3.0.1"),
            ("npm:ajv-formats@~3.0.1", "npm:ajv-formats@3.0.1"),
            ("npm:ajv-formats@3", "npm:ajv-formats@1.2.3"),
            ("npm:ajv-formats@latest", "npm:ajv-formats@1.2.3"),
            ("npm:@a/b", "npm:@a/b@1.2.3"),
            ("jsr:@std/path@*", "jsr:@std/path@1.2.3"),
        ] {
            assert_eq!(
                typed.parse::<PackageId>(),
                Err(WrongPackage::NoExactVersion {
                    typed: typed.to_owned(),
                    example: example.to_owned(),
                })
            );
        }
    }

    #[test]
    fn a_package_of_a_team_and_what_is_no_package_are_told_apart() {
        let team = "@team/price-rules";
        assert_eq!(
            team.parse::<PackageId>(),
            Err(WrongPackage::OfATeam(team.to_owned()))
        );
        for wrong in [
            "",
            "ajv",
            "ajv@1.0.0",
            "npm:",
            "npm:@1.0.0",
            "npm:../x@1.0.0",
            "npm:@a/../b@1.0.0",
            "npm:@a@1.0.0",
            "npm:a/b@1.0.0",
            "npm:.hidden@1.0.0",
            "npm:a b@1.0.0",
            "npm:a%2fb@1.0.0",
            "npm:a?x@1.0.0",
            "npm:__proto__@1.0.0",
            "jsr:path@1.0.0",
            "https://a.test/x.js",
        ] {
            assert_eq!(
                wrong.parse::<PackageId>(),
                Err(WrongPackage::NotAPackage(wrong.to_owned())),
                "{wrong}"
            );
        }
        let long = format!("npm:{}@1.0.0", "a".repeat(215));
        assert!(matches!(
            long.parse::<PackageId>(),
            Err(WrongPackage::NotAPackage(_))
        ));
    }

    #[test]
    fn the_checksum_is_the_sha_512_of_the_registry() {
        let of_abc = "sha512-3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9RU1EI2Q86A4qmslPpUyknw==";
        let checksum = PackageChecksum::of(b"abc");
        assert_eq!(checksum.to_string(), of_abc);
        assert_eq!(of_abc.parse(), Ok(checksum.clone()));
        assert_eq!(
            format!("sha1-qZk+NkcGgWq6PiVxeFDCbJzQ2J0= {of_abc}").parse(),
            Ok(checksum.clone())
        );
        assert!(checksum.hex().starts_with("ddaf35a193617aba"));
        for wrong in [
            "",
            "sha1-qZk+NkcGgWq6PiVxeFDCbJzQ2J0=",
            "sha512-",
            "sha512-YWJj",
        ] {
            assert_eq!(
                wrong.parse::<PackageChecksum>(),
                Err(ChecksumError),
                "{wrong}"
            );
        }
    }

    #[test]
    fn the_lock_gives_a_package_with_all_it_needs_or_nothing() {
        let mut lock: PackageLock = [
            (
                id("npm:a@1.0.0"),
                locked(10, &["npm:b@1.0.0", "npm:c@1.0.0"]),
            ),
            (id("npm:b@1.0.0"), locked(20, &["npm:a@1.0.0"])),
            (id("npm:other@1.0.0"), locked(400, &[])),
        ]
        .into_iter()
        .collect();
        assert_eq!(lock.with_all_it_needs(&id("npm:a@1.0.0")), None);
        assert_eq!(lock.with_all_it_needs(&id("npm:a@1.0.1")), None);
        lock.add(id("npm:c@1.0.0"), locked(3, &[]));
        let needed = lock.with_all_it_needs(&id("npm:a@1.0.0")).unwrap();
        let names: Vec<String> = needed.iter().map(|(id, _)| id.to_string()).collect();
        assert_eq!(names, ["npm:a@1.0.0", "npm:b@1.0.0", "npm:c@1.0.0"]);
        assert_eq!((needed.size(), lock.size()), (33, 433));
        lock.add(id("npm:huge@1.0.0"), locked(u64::MAX, &[]));
        assert_eq!(lock.size(), u64::MAX);
    }
}
