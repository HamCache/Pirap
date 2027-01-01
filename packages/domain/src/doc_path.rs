use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::name::{FileStem, NameError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocKind {
    Workspace,
    Globals,
    Collection,
    Folder,
    Request,
    Environment,
    Flow,
    Layout,
    Nft,
    LoadTest,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    #[error("no document of Pirap lives at this path")]
    UnknownPlace,
    #[error("{0} is the name of a file that Pirap keeps for itself")]
    ReservedStem(FileStem),
    #[error("a part of the path is not a usable name: {0}")]
    Name(#[from] NameError),
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DocPath {
    text: String,
    kind: DocKind,
}

const WORKSPACE: &str = "workspace.yaml";
const GLOBALS: &str = "globals.yaml";
const CERTIFICATES: &str = "certificates";
const COLLECTIONS: &str = "collections";
const ENVIRONMENTS: &str = "environments";
const FLOWS: &str = "flows";
const NFTS: &str = "nfts";
const LOAD_TESTS: &str = "loadtests";
const UNSAVED: &str = "unsaved";
const YAML: &str = ".yaml";
const SECRET: &str = ".secret";
const LOCAL: &str = ".local";

impl DocPath {
    pub fn workspace() -> Self {
        Self {
            text: WORKSPACE.to_owned(),
            kind: DocKind::Workspace,
        }
    }

    pub fn globals() -> Self {
        Self {
            text: GLOBALS.to_owned(),
            kind: DocKind::Globals,
        }
    }

    pub fn environment(stem: &FileStem) -> Self {
        Self {
            text: format!("{ENVIRONMENTS}/{stem}{YAML}"),
            kind: DocKind::Environment,
        }
    }

    pub fn collection(stem: &FileStem) -> Self {
        Self {
            text: format!("{COLLECTIONS}/{stem}/collection.yaml"),
            kind: DocKind::Collection,
        }
    }

    pub fn unsaved_request(stem: &FileStem) -> Self {
        Self {
            text: format!("{UNSAVED}/{stem}{YAML}"),
            kind: DocKind::Request,
        }
    }

    pub fn is_unsaved(&self) -> bool {
        self.directory() == UNSAVED
    }

    pub fn folder_in(&self, stem: &FileStem) -> Result<Self, PathError> {
        format!("{}/{stem}/folder.yaml", self.group_directory()?).parse()
    }

    pub fn request_in(&self, stem: &FileStem) -> Result<Self, PathError> {
        let path: Self = format!("{}/{stem}{YAML}", self.group_directory()?).parse()?;
        if path.kind == DocKind::Request {
            Ok(path)
        } else {
            Err(PathError::ReservedStem(stem.clone()))
        }
    }

    fn group_directory(&self) -> Result<&str, PathError> {
        match self.kind {
            DocKind::Collection | DocKind::Folder => Ok(self.directory()),
            DocKind::Workspace
            | DocKind::Globals
            | DocKind::Request
            | DocKind::Environment
            | DocKind::Flow
            | DocKind::Layout
            | DocKind::Nft
            | DocKind::LoadTest => Err(PathError::UnknownPlace),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn kind(&self) -> DocKind {
        self.kind
    }

    pub fn file_stem(&self) -> &str {
        match self.kind {
            DocKind::Collection | DocKind::Folder | DocKind::Flow | DocKind::Layout => {
                let directory = self.directory();
                directory
                    .rsplit_once('/')
                    .map_or(directory, |(_, name)| name)
            }
            DocKind::Workspace
            | DocKind::Globals
            | DocKind::Request
            | DocKind::Environment
            | DocKind::Nft
            | DocKind::LoadTest => {
                let file = self.without_extension();
                file.rsplit_once('/').map_or(file, |(_, name)| name)
            }
        }
    }

    pub fn enclosing_group(&self) -> Option<Self> {
        let above = match self.kind {
            DocKind::Request => self.directory(),
            DocKind::Folder => self.directory().rsplit_once('/')?.0,
            DocKind::Workspace
            | DocKind::Globals
            | DocKind::Collection
            | DocKind::Environment
            | DocKind::Flow
            | DocKind::Layout
            | DocKind::Nft
            | DocKind::LoadTest => return None,
        };
        let file = match above.split('/').collect::<Vec<_>>()[..] {
            [COLLECTIONS, _] => "collection.yaml",
            [COLLECTIONS, _, ..] => "folder.yaml",
            _ => return None,
        };
        format!("{above}/{file}").parse().ok()
    }

    pub fn is_of_a_collection(&self) -> bool {
        self.text.starts_with(COLLECTIONS)
    }

    pub fn groups_around(&self) -> Vec<Self> {
        std::iter::successors(self.enclosing_group(), Self::enclosing_group).collect()
    }

    pub fn holds(&self, other: &Self) -> bool {
        self != other
            && self
                .group_directory()
                .is_ok_and(|directory| other.is_below(directory))
    }

    pub fn moved_with(&self, item: &Self, to: &Self) -> Option<Self> {
        if self == item {
            return Some(to.clone());
        }
        let from = item.group_directory().ok()?;
        let into = to.group_directory().ok()?;
        let below = self.is_below(from).then(|| &self.text[from.len()..])?;
        format!("{into}{below}").parse().ok()
    }

    fn is_below(&self, directory: &str) -> bool {
        let below = self.text.strip_prefix(directory);
        below.is_some_and(|below| below.starts_with('/'))
    }

    pub fn secret_file(&self) -> String {
        format!("{}{SECRET}", self.without_extension())
    }

    pub fn local_file(&self) -> String {
        format!("{}{LOCAL}", self.without_extension())
    }

    pub fn certificates_file(&self) -> Option<String> {
        let (group, _) = self.text.rsplit_once('/')?;
        (self.kind == DocKind::Collection).then(|| format!("{group}/{CERTIFICATES}{LOCAL}"))
    }

    pub fn private_files(&self) -> Vec<String> {
        let beside = [self.secret_file(), self.local_file()].into_iter();
        beside.chain(self.certificates_file()).collect()
    }

    pub fn from_any_file(path: &str) -> Result<Self, PathError> {
        [SECRET, LOCAL]
            .iter()
            .find_map(|ending| path.strip_suffix(ending))
            .map_or_else(|| path.parse(), |base| format!("{base}{YAML}").parse())
    }

    fn without_extension(&self) -> &str {
        self.text.strip_suffix(YAML).unwrap_or(&self.text)
    }

    pub fn directory(&self) -> &str {
        self.text.rsplit_once('/').map_or("", |(above, _)| above)
    }
}

impl FromStr for DocPath {
    type Err = PathError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw {
            WORKSPACE => return Ok(Self::workspace()),
            GLOBALS => return Ok(Self::globals()),
            _ => {}
        }
        let mut parts = raw.split('/');
        let root = parts.next().ok_or(PathError::UnknownPlace)?;
        let file = parts
            .next_back()
            .and_then(|name| name.strip_suffix(YAML))
            .ok_or(PathError::UnknownPlace)?;
        let directories = parts.map(FileStem::parse).collect::<Result<Vec<_>, _>>()?;
        let stem = FileStem::parse(file)?;
        let kind = kind_at(root, &directories, &stem)?;
        let text = std::iter::once(root)
            .chain(directories.iter().map(FileStem::as_str))
            .chain(std::iter::once(stem.as_str()))
            .collect::<Vec<_>>()
            .join("/")
            + YAML;
        Ok(Self { text, kind })
    }
}

fn kind_at(root: &str, directories: &[FileStem], stem: &FileStem) -> Result<DocKind, PathError> {
    let reserved = |names: &[(&str, Option<DocKind>)], other: DocKind| {
        let key = stem.clash_key();
        match names.iter().find(|(name, _)| *name == key) {
            Some((name, Some(kind))) if *name == stem.as_str() => Ok(*kind),
            Some(_) => Err(PathError::ReservedStem(stem.clone())),
            None => Ok(other),
        }
    };
    match (root, directories) {
        (COLLECTIONS, [_]) => reserved(
            &[
                ("collection", Some(DocKind::Collection)),
                ("folder", None),
                (CERTIFICATES, None),
            ],
            DocKind::Request,
        ),
        (COLLECTIONS, [_, _, ..]) => reserved(
            &[("folder", Some(DocKind::Folder)), ("collection", None)],
            DocKind::Request,
        ),
        (FLOWS, [_]) => reserved(
            &[
                ("flow", Some(DocKind::Flow)),
                ("layout", Some(DocKind::Layout)),
            ],
            DocKind::Request,
        ),
        (ENVIRONMENTS, []) => Ok(DocKind::Environment),
        (NFTS, []) => Ok(DocKind::Nft),
        (LOAD_TESTS, []) => Ok(DocKind::LoadTest),
        (UNSAVED, []) => Ok(DocKind::Request),
        _ => Err(PathError::UnknownPlace),
    }
}

impl fmt::Display for DocPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl From<DocPath> for String {
    fn from(path: DocPath) -> Self {
        path.text
    }
}

impl TryFrom<String> for DocPath {
    type Error = PathError;

    fn try_from(raw: String) -> Result<Self, Self::Error> {
        raw.parse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_that_is_in_no_collection_has_a_place_of_its_own() {
        let stem = FileStem::parse("request").unwrap();
        let path = DocPath::unsaved_request(&stem);
        assert_eq!(path.as_str().parse::<DocPath>().unwrap(), path);
        assert!(path.is_unsaved());
        assert_eq!(path.kind(), DocKind::Request);
        assert_eq!(path.enclosing_group(), None);
        let saved: DocPath = "collections/unsaved/request.yaml".parse().unwrap();
        assert!(!saved.is_unsaved());
    }

    fn stem(raw: &str) -> FileStem {
        FileStem::parse(raw).unwrap()
    }

    fn path(raw: &str) -> DocPath {
        raw.parse().unwrap()
    }

    #[test]
    fn the_place_of_a_file_decides_its_kind() {
        for (raw, kind) in [
            ("workspace.yaml", DocKind::Workspace),
            ("globals.yaml", DocKind::Globals),
            ("collections/orders/collection.yaml", DocKind::Collection),
            ("collections/orders/refunds/folder.yaml", DocKind::Folder),
            ("collections/orders/a/b/folder.yaml", DocKind::Folder),
            ("collections/orders/create order.yaml", DocKind::Request),
            ("collections/orders/a/b/สร้าง.yaml", DocKind::Request),
            ("environments/dev.yaml", DocKind::Environment),
            ("flows/checkout/flow.yaml", DocKind::Flow),
            ("flows/checkout/layout.yaml", DocKind::Layout),
            ("flows/checkout/create-order.yaml", DocKind::Request),
            ("nfts/before-production.yaml", DocKind::Nft),
            ("loadtests/ramp-up.yaml", DocKind::LoadTest),
        ] {
            assert_eq!(path(raw).kind(), kind, "{raw}");
            assert_eq!(path(raw).as_str(), raw);
        }
    }

    #[test]
    fn a_path_cannot_leave_the_workspace() {
        for raw in [
            "",
            "/etc/passwd.yaml",
            "../secrets.yaml",
            "environments/../../x.yaml",
            "environments/./dev.yaml",
            "environments//dev.yaml",
            "environments/dev",
            "environments/dev.yml",
            "environments/dev.secret",
            "environments/a/dev.yaml",
            "collections/orders.yaml",
            "history/x.yaml",
            "environments/.yaml",
            "environments/a\0.yaml",
            "collections/orders/Collection.yaml",
            "flows/checkout/FLOW.yaml",
            "flows/checkout/\u{fb02}ow.yaml",
        ] {
            assert!(raw.parse::<DocPath>().is_err(), "{raw:?}");
        }
    }

    #[test]
    fn a_request_cannot_take_the_file_of_its_collection() {
        let orders = DocPath::collection(&stem("orders"));
        for name in ["collection", "folder", "Collection", "FOLDER"] {
            let reserved = Err(PathError::ReservedStem(stem(name)));
            assert_eq!(orders.request_in(&stem(name)), reserved);
            let refunds = orders.folder_in(&stem("refunds")).unwrap();
            assert_eq!(refunds.request_in(&stem(name)), reserved);
        }
        for name in ["certificates", "Certificates"] {
            let reserved = Err(PathError::ReservedStem(stem(name)));
            assert_eq!(orders.request_in(&stem(name)), reserved);
            let refunds = orders.folder_in(&stem("refunds")).unwrap();
            assert!(refunds.request_in(&stem(name)).is_ok());
        }
        let paths = "collections/orders/certificates.local";
        assert_eq!(orders.certificates_file().as_deref(), Some(paths));
        let refunds = orders.folder_in(&stem("refunds")).unwrap();
        assert_eq!(refunds.certificates_file(), None);
        assert!(DocPath::from_any_file(paths).is_err());
    }

    #[test]
    fn sidecars_sit_beside_their_document() {
        let dev = path("environments/dev.yaml");
        assert_eq!(dev.secret_file(), "environments/dev.secret");
        assert_eq!(dev.local_file(), "environments/dev.local");
        assert_eq!(
            path("flows/checkout/flow.yaml").secret_file(),
            "flows/checkout/flow.secret"
        );
        for file in [dev.secret_file(), dev.local_file(), dev.to_string()] {
            assert_eq!(DocPath::from_any_file(&file), Ok(dev.clone()));
        }
        assert!(DocPath::from_any_file("cookies.secret").is_err());
    }

    #[test]
    fn a_request_knows_the_groups_around_it() {
        let orders = DocPath::collection(&stem("orders"));
        let refunds = orders.folder_in(&stem("refunds")).unwrap();
        let request = refunds.request_in(&stem("create")).unwrap();
        assert_eq!(request.as_str(), "collections/orders/refunds/create.yaml");
        assert_eq!(request.enclosing_group(), Some(refunds.clone()));
        assert_eq!(refunds.enclosing_group(), Some(orders.clone()));
        assert_eq!(orders.enclosing_group(), None);
        assert_eq!(path("flows/checkout/pay.yaml").enclosing_group(), None);
        assert_eq!(request.folder_in(&stem("x")), Err(PathError::UnknownPlace));
    }

    #[test]
    fn a_document_moves_with_the_group_around_it() {
        let orders = path("collections/orders/collection.yaml");
        let refunds = path("collections/orders/refunds/folder.yaml");
        let deep = path("collections/orders/refunds/old/create.yaml");
        let beside = path("collections/orders/refunds2/create.yaml");
        let old = path("collections/orders/refunds/old/folder.yaml");
        assert_eq!(deep.groups_around(), [old, refunds.clone(), orders.clone()]);
        assert!(orders.holds(&refunds) && refunds.holds(&deep));
        assert!(!refunds.holds(&refunds) && !refunds.holds(&beside));
        assert!(!deep.holds(&deep));

        let to = path("collections/users/back/folder.yaml");
        let moved = |document: &DocPath| document.moved_with(&refunds, &to);
        assert_eq!(moved(&refunds), Some(to.clone()));
        assert_eq!(
            moved(&deep),
            Some(path("collections/users/back/old/create.yaml"))
        );
        assert_eq!(moved(&beside), None);
        assert_eq!(moved(&orders), None);
        let request = path("collections/users/create.yaml");
        assert_eq!(deep.moved_with(&deep, &request), Some(request.clone()));
        assert_eq!(beside.moved_with(&deep, &request), None);
    }

    #[test]
    fn the_stem_is_the_name_in_the_tree() {
        for (raw, name) in [
            ("collections/orders/collection.yaml", "orders"),
            ("collections/orders/refunds/folder.yaml", "refunds"),
            ("collections/orders/create.yaml", "create"),
            ("environments/dev.yaml", "dev"),
            ("flows/checkout/flow.yaml", "checkout"),
            ("workspace.yaml", "workspace"),
        ] {
            assert_eq!(path(raw).file_stem(), name);
        }
    }

    #[test]
    fn serde_refuses_a_bad_path() {
        assert!(serde_json::from_str::<DocPath>(r#""../x.yaml""#).is_err());
        assert_eq!(
            serde_json::to_string(&DocPath::globals()).unwrap(),
            r#""globals.yaml""#
        );
    }
}
