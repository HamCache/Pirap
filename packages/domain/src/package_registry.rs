use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::Deserialize;
use serde_json::Value;

use crate::package_lock::{
    PackageChecksum, PackageDependencies, PackageId, PackageLock, PackageName,
};
use crate::package_version::{PackageVersion, VersionRange};

pub const MOST_PACKAGES_OF_ONE: usize = 500;

const LATEST: &str = "latest";
const OTHER_NAME: &str = "npm:";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error("the answer of the registry for {0} cannot be read")]
    Unreadable(PackageName),
    #[error("the registry has no {name} {wanted}")]
    NoSuchVersion { name: PackageName, wanted: String },
    #[error("the registry gives no SHA-512 for {0}")]
    NoChecksum(PackageId),
    #[error("{package} needs {name} from {wanted}, which is not in the registry")]
    OutsideTheRegistry {
        package: Box<PackageId>,
        name: String,
        wanted: String,
    },
    #[error("{0} needs a part that is built for one kind of computer")]
    NeedsANativePart(PackageId),
    #[error("{0} needs more than {MOST_PACKAGES_OF_ONE} packages")]
    TooMany(PackageId),
}

#[derive(Debug, Clone, Deserialize)]
pub struct PackageOffers {
    versions: BTreeMap<String, Value>,
    #[serde(rename = "dist-tags", default)]
    tags: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Offer {
    dist: Archive,
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
    #[serde(default)]
    peer_dependencies: BTreeMap<String, String>,
    #[serde(default)]
    optional_dependencies: Value,
    #[serde(default)]
    peer_dependencies_meta: BTreeMap<String, Peer>,
    #[serde(default)]
    gypfile: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Archive {
    tarball: String,
    integrity: Option<String>,
    unpacked_size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct Peer {
    #[serde(default)]
    optional: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedPackage {
    pub id: PackageId,
    pub archive: String,
    pub checksum: PackageChecksum,
    pub size: Option<u64>,
    pub dependencies: PackageDependencies,
}

struct Need {
    called: String,
    name: PackageName,
    wanted: String,
}

impl PackageOffers {
    pub fn read(name: &PackageName, answer: &[u8]) -> Result<Self, RegistryError> {
        serde_json::from_slice(answer).map_err(|_| RegistryError::Unreadable(name.clone()))
    }

    fn versions(&self) -> impl Iterator<Item = PackageVersion> {
        self.versions.keys().filter_map(|text| text.parse().ok())
    }

    fn best_for(&self, wanted: &str) -> Option<PackageVersion> {
        let Ok(range) = wanted.parse::<VersionRange>() else {
            let version = self.tags.get(wanted)?;
            return version.parse().ok();
        };
        let latest = self.tags.get(LATEST).and_then(|text| text.parse().ok());
        latest
            .filter(|version| range.holds(version))
            .or_else(|| self.versions().filter(|one| range.holds(one)).max())
    }

    fn offer(&self, package: &PackageId) -> Result<Offer, RegistryError> {
        let found = self.versions.get(&package.version.to_string());
        let found = found.ok_or_else(|| RegistryError::NoSuchVersion {
            name: package.name.clone(),
            wanted: package.version.to_string(),
        })?;
        let offer: Offer = Offer::deserialize(found)
            .map_err(|_| RegistryError::Unreadable(package.name.clone()))?;
        if offer.gypfile {
            return Err(RegistryError::NeedsANativePart(package.clone()));
        }
        Ok(offer)
    }
}

impl Offer {
    fn checksum(&self, package: &PackageId) -> Result<PackageChecksum, RegistryError> {
        let written = self.dist.integrity.as_deref().unwrap_or_default();
        let checksum = written.parse();
        checksum.map_err(|_| RegistryError::NoChecksum(package.clone()))
    }

    fn needs(&self, package: &PackageId) -> Result<Vec<Need>, RegistryError> {
        let is_needed = |name: &str| self.optional_dependencies.get(name).is_none();
        let is_optional = |name: &str| {
            let peer = self.peer_dependencies_meta.get(name);
            peer.is_some_and(|peer| peer.optional)
        };
        let peers = self.peer_dependencies.iter();
        let peers =
            peers.filter(|(name, _)| !is_optional(name) && !self.dependencies.contains_key(*name));
        let all = self.dependencies.iter().chain(peers);
        all.filter(|(called, _)| is_needed(called))
            .map(|(called, wanted)| need(package, called, wanted))
            .collect()
    }
}

fn need(package: &PackageId, called: &str, wanted: &str) -> Result<Need, RegistryError> {
    let (name, range) = match wanted.strip_prefix(OTHER_NAME) {
        Some(other) => match other.rfind('@').filter(|at| *at > 0) {
            Some(at) => (&other[..at], &other[at + 1..]),
            None => (other, ""),
        },
        None => (called, wanted),
    };
    let is_in_the_registry = !range.contains([':', '/']);
    PackageName::in_npm(name)
        .filter(|_| is_in_the_registry && PackageName::in_npm(called).is_some())
        .map(|name| Need {
            called: called.to_owned(),
            name,
            wanted: range.to_owned(),
        })
        .ok_or_else(|| RegistryError::OutsideTheRegistry {
            package: Box::new(package.clone()),
            name: called.to_owned(),
            wanted: wanted.to_owned(),
        })
}

struct Planner<'a, Ask> {
    lock: &'a PackageLock,
    ask: Ask,
    offers: BTreeMap<PackageName, PackageOffers>,
    known: BTreeSet<PackageId>,
    waiting: VecDeque<PackageId>,
}

impl<E, Ask> Planner<'_, Ask>
where
    E: From<RegistryError>,
    Ask: FnMut(&PackageName) -> Result<PackageOffers, E>,
{
    fn offers_of(&mut self, name: &PackageName) -> Result<&PackageOffers, E> {
        if !self.offers.contains_key(name) {
            let offers = (self.ask)(name)?;
            self.offers.insert(name.clone(), offers);
        }
        let offers = self.offers.get(name);
        Ok(offers.ok_or_else(|| RegistryError::Unreadable(name.clone()))?)
    }

    fn one_that_is_known(&self, need: &Need) -> Option<PackageId> {
        let range: VersionRange = need.wanted.parse().ok()?;
        let fits = |one: &&PackageId| one.name == need.name && range.holds(&one.version);
        let planned = self.known.iter().filter(fits).max();
        let locked = || self.lock.iter().map(|(one, _)| one).filter(fits).max();
        planned.or_else(locked).cloned()
    }

    fn choose(&mut self, need: &Need) -> Result<PackageId, E> {
        if let Some(known) = self.one_that_is_known(need) {
            return Ok(known);
        }
        let version = self.offers_of(&need.name)?.best_for(&need.wanted);
        let version = version.ok_or_else(|| RegistryError::NoSuchVersion {
            name: need.name.clone(),
            wanted: need.wanted.clone(),
        })?;
        Ok(PackageId {
            name: need.name.clone(),
            version,
        })
    }

    fn plan_one(&mut self, package: PackageId) -> Result<PlannedPackage, E> {
        let offer = self.offers_of(&package.name)?.offer(&package)?;
        let locked = self.lock.get(&package);
        let (checksum, dependencies) = match locked {
            Some(locked) => (locked.checksum.clone(), locked.dependencies.clone()),
            None => {
                let checksum = offer.checksum(&package)?;
                let mut chosen = PackageDependencies::new();
                for need in offer.needs(&package)? {
                    let one = self.choose(&need)?;
                    self.add(&one);
                    chosen.insert(need.called, one);
                }
                (checksum, chosen)
            }
        };
        for needed in dependencies.values() {
            self.add(needed);
        }
        Ok(PlannedPackage {
            id: package,
            archive: offer.dist.tarball,
            checksum,
            size: locked.map(|one| one.size).or(offer.dist.unpacked_size),
            dependencies,
        })
    }

    fn add(&mut self, package: &PackageId) {
        if self.known.insert(package.clone()) {
            self.waiting.push_back(package.clone());
        }
    }
}

pub fn plan_packages<E: From<RegistryError>>(
    wanted: &PackageId,
    lock: &PackageLock,
    ask: impl FnMut(&PackageName) -> Result<PackageOffers, E>,
) -> Result<Vec<PlannedPackage>, E> {
    let mut planner = Planner {
        lock,
        ask,
        offers: BTreeMap::new(),
        known: BTreeSet::new(),
        waiting: VecDeque::new(),
    };
    planner.add(wanted);
    let mut planned = Vec::new();
    while let Some(next) = planner.waiting.pop_front() {
        if planner.known.len() > MOST_PACKAGES_OF_ONE {
            return Err(RegistryError::TooMany(wanted.clone()).into());
        }
        planned.push(planner.plan_one(next)?);
    }
    Ok(planned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::LockedPackage;

    fn id(text: &str) -> PackageId {
        text.parse().unwrap()
    }

    fn offer(name: &str, version: &str, more: &Value) -> Value {
        let checksum = PackageChecksum::of(format!("{name}@{version}").as_bytes());
        let mut offer = json!({
            "name": name,
            "version": version,
            "dist": {
                "tarball": format!("https://registry.test/{name}/-/{version}.tgz"),
                "integrity": checksum.to_string(),
                "unpackedSize": 1000,
            },
        });
        for (key, value) in more.as_object().unwrap() {
            offer[key] = value.clone();
        }
        offer
    }

    type Answers = BTreeMap<&'static str, Value>;

    fn answer(name: &str, latest: &str, versions: &[(&str, Value)]) -> Value {
        let versions: serde_json::Map<_, _> = (versions.iter())
            .map(|(version, more)| ((*version).to_owned(), offer(name, version, more)))
            .collect();
        json!({ "name": name, "dist-tags": { "latest": latest }, "versions": versions })
    }

    fn plan(
        wanted: &str,
        lock: &PackageLock,
        answers: &Answers,
    ) -> Result<Vec<PlannedPackage>, RegistryError> {
        let mut asked = BTreeSet::new();
        plan_packages(&id(wanted), lock, |name| {
            assert!(asked.insert(name.clone()), "{name} is asked for once");
            let answer = answers.get(name.for_npm().as_str()).cloned();
            PackageOffers::read(name, answer.unwrap_or_default().to_string().as_bytes())
        })
    }

    fn names(planned: &[PlannedPackage]) -> Vec<String> {
        planned.iter().map(|one| one.id.to_string()).collect()
    }

    fn with(name: &str, wanted: &str) -> Value {
        json!({ "dependencies": { name: wanted } })
    }

    #[test]
    fn a_package_is_planned_with_everything_it_needs() {
        let of_formats = json!({
            "dependencies": { "ajv": "^8.0.0" },
            "peerDependencies": { "ajv": "^8.0.0", "peer": "1", "may-miss": "1" },
            "peerDependenciesMeta": { "may-miss": { "optional": true } },
            "optionalDependencies": { "fsevents": "2" },
            "devDependencies": { "jest": "29" },
        });
        let answers = Answers::from([
            (
                "ajv-formats",
                answer("ajv-formats", "3.0.1", &[("3.0.1", of_formats)]),
            ),
            (
                "ajv",
                answer(
                    "ajv",
                    "8.17.1",
                    &[
                        ("8.0.0", json!({})),
                        ("8.17.1", with("uri", "^3")),
                        ("8.18.0", json!({})),
                        ("9.0.0", json!({})),
                    ],
                ),
            ),
            (
                "uri",
                answer(
                    "uri",
                    "4.0.0",
                    &[
                        ("3.0.1", json!({})),
                        ("3.0.3", json!({})),
                        ("4.0.0", json!({})),
                    ],
                ),
            ),
            (
                "peer",
                answer("peer", "1.0.0", &[("1.0.0", with("ajv-formats", "*"))]),
            ),
        ]);
        let planned = plan("npm:ajv-formats@3.0.1", &PackageLock::default(), &answers).unwrap();
        assert_eq!(
            names(&planned),
            [
                "npm:ajv-formats@3.0.1",
                "npm:ajv@8.17.1",
                "npm:peer@1.0.0",
                "npm:uri@3.0.3"
            ]
        );
        let first = &planned[0];
        assert_eq!(
            first.archive,
            "https://registry.test/ajv-formats/-/3.0.1.tgz"
        );
        assert_eq!(first.checksum, PackageChecksum::of(b"ajv-formats@3.0.1"));
        assert_eq!(first.size, Some(1000));
        assert_eq!(first.dependencies.get("ajv"), Some(&id("npm:ajv@8.17.1")));
    }

    #[test]
    fn a_need_that_is_also_optional_is_neither_asked_about_nor_planned() {
        let native = answer("b", "1.0.0", &[("1.0.0", json!({ "gypfile": true }))]);
        for field in ["dependencies", "peerDependencies"] {
            let more = json!({ field: { "b": "1" }, "optionalDependencies": { "b": "1" } });
            let answers = Answers::from([
                ("a", answer("a", "1.0.0", &[("1.0.0", more)])),
                ("b", native.clone()),
            ]);
            let planned = plan("npm:a@1.0.0", &PackageLock::default(), &answers);
            assert_eq!(
                planned.map(|all| names(&all)),
                Ok(vec!["npm:a@1.0.0".to_owned()])
            );
        }
    }

    #[test]
    fn a_package_of_jsr_needs_others_of_jsr_by_their_name_in_npm() {
        let answers = Answers::from([
            (
                "@jsr/std__path",
                answer(
                    "@jsr/std__path",
                    "1.0.8",
                    &[("1.0.8", with("@jsr/std__internal", "^1.0.5"))],
                ),
            ),
            (
                "@jsr/std__internal",
                answer("@jsr/std__internal", "1.0.5", &[("1.0.5", json!({}))]),
            ),
        ]);
        let planned = plan("jsr:@std/path@1.0.8", &PackageLock::default(), &answers).unwrap();
        assert_eq!(
            names(&planned),
            ["jsr:@std/path@1.0.8", "jsr:@std/internal@1.0.5"]
        );
        assert_eq!(
            planned[0].dependencies.get("@jsr/std__internal"),
            Some(&id("jsr:@std/internal@1.0.5"))
        );
    }

    #[test]
    fn a_need_may_have_another_name_or_a_tag() {
        let answers = Answers::from([
            (
                "a",
                answer(
                    "a",
                    "1.0.0",
                    &[(
                        "1.0.0",
                        json!({ "dependencies": { "old-b": "npm:@x/b@^1", "c": "next" } }),
                    )],
                ),
            ),
            (
                "@x/b",
                answer(
                    "@x/b",
                    "2.0.0",
                    &[("1.4.0", json!({})), ("2.0.0", json!({}))],
                ),
            ),
            (
                "c",
                json!({
                    "dist-tags": { "next": "3.0.0-rc.1" },
                    "versions": { "3.0.0-rc.1": offer("c", "3.0.0-rc.1", &json!({})), "odd": 7 },
                }),
            ),
        ]);
        let planned = plan("npm:a@1.0.0", &PackageLock::default(), &answers).unwrap();
        let needs = &planned[0].dependencies;
        assert_eq!(needs.get("old-b"), Some(&id("npm:@x/b@1.4.0")));
        assert_eq!(needs.get("c"), Some(&id("npm:c@3.0.0-rc.1")));
    }

    #[test]
    fn what_the_lock_says_decides_and_a_version_it_has_is_used_again() {
        let answers = Answers::from([
            ("a", answer("a", "1.0.0", &[("1.0.0", with("b", "^1"))])),
            ("new", answer("new", "1.0.0", &[("1.0.0", with("b", "^1"))])),
            (
                "b",
                answer("b", "1.9.0", &[("1.2.0", json!({})), ("1.9.0", json!({}))]),
            ),
        ]);
        let saved = |text: &[u8], needs: PackageDependencies| LockedPackage {
            checksum: PackageChecksum::of(text),
            size: 7,
            dependencies: needs,
        };
        let b = id("npm:b@1.2.0");
        let needs = PackageDependencies::from([("b".to_owned(), b.clone())]);
        let lock: PackageLock = [
            (id("npm:a@1.0.0"), saved(b"saved a", needs)),
            (b, saved(b"saved b", PackageDependencies::new())),
        ]
        .into_iter()
        .collect();
        let planned = plan("npm:a@1.0.0", &lock, &answers).unwrap();
        assert_eq!(names(&planned), ["npm:a@1.0.0", "npm:b@1.2.0"]);
        assert_eq!(planned[0].checksum, PackageChecksum::of(b"saved a"));
        assert_eq!(planned[1].checksum, PackageChecksum::of(b"saved b"));
        assert_eq!(planned[1].size, Some(7));
        let planned = plan("npm:new@1.0.0", &lock, &answers).unwrap();
        assert_eq!(names(&planned), ["npm:new@1.0.0", "npm:b@1.2.0"]);
    }

    #[test]
    fn what_cannot_be_used_says_which_package_and_why() {
        let wanted = id("npm:a@1.0.0");
        let missing = |wanted: &str, name: &str| RegistryError::NoSuchVersion {
            name: id(&format!("npm:{name}@1.0.0")).name,
            wanted: wanted.to_owned(),
        };
        let outside = |from: &str| RegistryError::OutsideTheRegistry {
            package: Box::new(wanted.clone()),
            name: "b".to_owned(),
            wanted: from.to_owned(),
        };
        let git = "git+https://git.test/b.git";
        for (more, problem) in [
            (with("b", "^2"), missing("^2", "b")),
            (with("b", "beta"), missing("beta", "b")),
            (with("b", git), outside(git)),
            (with("b", "owner/b"), outside("owner/b")),
            (with("b", "file:../b"), outside("file:../b")),
            (
                json!({ "gypfile": true }),
                RegistryError::NeedsANativePart(wanted.clone()),
            ),
            (
                json!({ "dist": { "tarball": "x", "integrity": "sha1-qZk+NkcGgWq6PiVxeFDCbJzQ2J0=" } }),
                RegistryError::NoChecksum(wanted.clone()),
            ),
            (
                json!({ "dist": { "tarball": "x" } }),
                RegistryError::NoChecksum(wanted.clone()),
            ),
            (
                json!({ "dist": {} }),
                RegistryError::Unreadable(wanted.name.clone()),
            ),
        ] {
            let answers = Answers::from([
                ("a", answer("a", "1.0.0", &[("1.0.0", more)])),
                ("b", answer("b", "1.0.0", &[("1.0.0", json!({}))])),
            ]);
            assert_eq!(
                plan("npm:a@1.0.0", &PackageLock::default(), &answers),
                Err(problem)
            );
        }
        let answers = Answers::from([("a", answer("a", "2.0.0", &[("2.0.0", json!({}))]))]);
        assert_eq!(
            plan("npm:a@1.0.0", &PackageLock::default(), &answers),
            Err(missing("1.0.0", "a"))
        );
        let nothing = plan("npm:a@1.0.0", &PackageLock::default(), &Answers::new());
        assert_eq!(nothing, Err(RegistryError::Unreadable(wanted.name)));
    }

    #[test]
    fn a_package_with_an_endless_list_of_needs_is_refused() {
        let wanted = id("npm:p0@1.0.0");
        let mut asked = 0;
        let planned = plan_packages(&wanted, &PackageLock::default(), |name| {
            asked += 1;
            let at: usize = name.as_str()[1..].parse().unwrap();
            let next = with(&format!("p{}", at + 1), "1");
            let answer = answer(name.as_str(), "1.0.0", &[("1.0.0", next)]);
            PackageOffers::read(name, answer.to_string().as_bytes())
        });
        assert_eq!(planned, Err(RegistryError::TooMany(wanted)));
        assert_eq!(asked, 501);
    }
}
