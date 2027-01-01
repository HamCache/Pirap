use indexmap::IndexMap;
use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::address::{Address, names_a_port};
use crate::doc_path::{DocKind, DocPath};
use crate::format::FormatVersion;
use crate::history::EntryId;
use crate::request::{ProxyChoice, Request};
use crate::text::text_value;
use crate::variable::{ImportKind, Variable};

pub type Extra = IndexMap<String, serde_json::Value>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Document {
    Workspace(Workspace),
    Globals(Globals),
    Collection(Group),
    Folder(Group),
    Request(Box<Request>),
    Environment(Environment),
}

impl Document {
    pub fn scripts(&self) -> Option<&Scripts> {
        match self {
            Self::Collection(group) | Self::Folder(group) => Some(&group.scripts),
            Self::Request(request) => Some(&request.scripts),
            Self::Workspace(_) | Self::Globals(_) | Self::Environment(_) => None,
        }
    }

    pub fn is_supported(kind: DocKind) -> bool {
        match kind {
            DocKind::Workspace
            | DocKind::Globals
            | DocKind::Collection
            | DocKind::Folder
            | DocKind::Request
            | DocKind::Environment => true,
            DocKind::Flow | DocKind::Layout | DocKind::Nft | DocKind::LoadTest => false,
        }
    }

    pub fn kind(&self) -> DocKind {
        match self {
            Self::Workspace(_) => DocKind::Workspace,
            Self::Globals(_) => DocKind::Globals,
            Self::Collection(_) => DocKind::Collection,
            Self::Folder(_) => DocKind::Folder,
            Self::Request(_) => DocKind::Request,
            Self::Environment(_) => DocKind::Environment,
        }
    }

    pub fn title<'a>(&'a self, path: &'a DocPath) -> &'a str {
        let name = match self {
            Self::Workspace(workspace) => &workspace.name,
            Self::Globals(_) => "",
            Self::Collection(group) | Self::Folder(group) => &group.name,
            Self::Request(request) => &request.name,
            Self::Environment(environment) => &environment.name,
        };
        if name.is_empty() {
            path.file_stem()
        } else {
            name
        }
    }

    pub fn group(&self) -> Option<&Group> {
        match self {
            Self::Collection(group) | Self::Folder(group) => Some(group),
            Self::Workspace(_) | Self::Globals(_) | Self::Request(_) | Self::Environment(_) => None,
        }
    }

    pub fn group_mut(&mut self) -> Option<&mut Group> {
        match self {
            Self::Collection(group) | Self::Folder(group) => Some(group),
            Self::Workspace(_) | Self::Globals(_) | Self::Request(_) | Self::Environment(_) => None,
        }
    }

    pub fn proxy(&self) -> Option<&ProxyChoice> {
        match self {
            Self::Collection(group) | Self::Folder(group) => Some(&group.proxy),
            Self::Request(request) => Some(&request.settings.proxy),
            Self::Workspace(_) | Self::Globals(_) | Self::Environment(_) => None,
        }
    }

    pub fn proxy_mut(&mut self) -> Option<&mut ProxyChoice> {
        match self {
            Self::Collection(group) | Self::Folder(group) => Some(&mut group.proxy),
            Self::Request(request) => Some(&mut request.settings.proxy),
            Self::Workspace(_) | Self::Globals(_) | Self::Environment(_) => None,
        }
    }

    pub fn variables(&self) -> &[Variable] {
        match self {
            Self::Workspace(_) | Self::Request(_) => &[],
            Self::Globals(globals) => &globals.variables,
            Self::Collection(group) | Self::Folder(group) => &group.variables,
            Self::Environment(environment) => &environment.variables,
        }
    }

    pub fn variables_mut(&mut self) -> Option<&mut Vec<Variable>> {
        match self {
            Self::Workspace(_) | Self::Request(_) => None,
            Self::Globals(globals) => Some(&mut globals.variables),
            Self::Collection(group) | Self::Folder(group) => Some(&mut group.variables),
            Self::Environment(environment) => Some(&mut environment.variables),
        }
    }

    pub fn read_file<'de, D: Deserializer<'de>>(
        kind: DocKind,
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let mut document = match kind {
            DocKind::Workspace => Self::Workspace(Workspace::deserialize(deserializer)?),
            DocKind::Globals => Self::Globals(Globals::deserialize(deserializer)?),
            DocKind::Collection => Self::Collection(Group::deserialize(deserializer)?),
            DocKind::Folder => Self::Folder(Group::deserialize(deserializer)?),
            DocKind::Request => Self::Request(Box::new(Request::deserialize(deserializer)?)),
            DocKind::Environment => Self::Environment(Environment::deserialize(deserializer)?),
            DocKind::Flow | DocKind::Layout | DocKind::Nft | DocKind::LoadTest => {
                return Err(D::Error::custom("this version cannot read this kind"));
            }
        };
        document.extra_mut().shift_remove(FormatVersion::KEY);
        Ok(document)
    }

    pub fn write_file<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.extra().contains_key(FormatVersion::KEY) {
            return Err(S::Error::custom("the format number is written once"));
        }
        match self {
            Self::Workspace(body) => FileBody::new(body).serialize(serializer),
            Self::Globals(body) => FileBody::new(body).serialize(serializer),
            Self::Collection(body) | Self::Folder(body) => {
                FileBody::new(body).serialize(serializer)
            }
            Self::Request(body) => FileBody::new(&**body).serialize(serializer),
            Self::Environment(body) => FileBody::new(body).serialize(serializer),
        }
    }

    fn extra(&self) -> &Extra {
        match self {
            Self::Workspace(body) => &body.extra,
            Self::Globals(body) => &body.extra,
            Self::Collection(body) | Self::Folder(body) => &body.extra,
            Self::Request(body) => &body.extra,
            Self::Environment(body) => &body.extra,
        }
    }

    fn extra_mut(&mut self) -> &mut Extra {
        match self {
            Self::Workspace(body) => &mut body.extra,
            Self::Globals(body) => &mut body.extra,
            Self::Collection(body) | Self::Folder(body) => &mut body.extra,
            Self::Request(body) => &mut body.extra,
            Self::Environment(body) => &mut body.extra,
        }
    }
}

#[derive(Serialize)]
struct FileBody<'a, T: Serialize> {
    pirap: FormatVersion,
    #[serde(flatten)]
    body: &'a T,
}

impl<'a, T: Serialize> FileBody<'a, T> {
    fn new(body: &'a T) -> Self {
        Self {
            pirap: FormatVersion::CURRENT,
            body,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Workspace {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header_sets: Vec<HeaderSet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeaderSet {
    pub name: String,
    #[serde(default)]
    pub headers: Vec<HeaderEntry>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeaderEntry {
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "enabled", skip_serializing_if = "Clone::clone")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl HeaderEntry {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            enabled: true,
            description: String::new(),
            extra: Extra::new(),
        }
    }
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Globals {
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Group {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub docs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthData>,
    #[serde(default, skip_serializing_if = "Scripts::is_empty")]
    pub scripts: Scripts,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<HeaderEntry>,
    #[serde(default, skip_serializing_if = "Presets::is_empty")]
    pub presets: Presets,
    #[serde(default, skip_serializing_if = "ProxyChoice::is_inherited")]
    pub proxy: ProxyChoice,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub client_certificates: Vec<CertificateRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<Variable>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Presets {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<RequestKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Presets {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    #[default]
    Http,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CertificateRow {
    pub id: CertificateId,
    pub host: String,
    #[serde(default = "enabled", skip_serializing_if = "Clone::clone")]
    pub enabled: bool,
    pub kind: CertificateKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub passphrase: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl CertificateRow {
    pub fn new(id: CertificateId, kind: CertificateKind) -> Self {
        Self {
            id,
            host: String::new(),
            enabled: true,
            kind,
            passphrase: String::new(),
            extra: Extra::new(),
        }
    }

    pub fn is_for(&self, address: &Address) -> bool {
        let host = self.host.trim();
        let (host, takes_any_below) = match host.strip_prefix("*.") {
            Some(below) => (below, true),
            None => (host, false),
        };
        let Ok(wanted) = Address::of(&format!("https://{host}")) else {
            return false;
        };
        let is_the_host = if takes_any_below {
            let below = address.host.strip_suffix(&wanted.host);
            below.is_some_and(|rest| rest.len() > 1 && rest.ends_with('.'))
        } else {
            address.host == wanted.host
        };
        let is_the_port = !names_a_port(host) || address.port == wanted.port;
        self.enabled && address.is_tls && is_the_host && is_the_port
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificateKind {
    Pem,
    Pfx,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the id of a client certificate has only letters a to z, digits, - and _")]
pub struct CertificateIdError;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CertificateId(String);

text_value!(CertificateId, CertificateIdError);

impl CertificateId {
    pub fn parse(raw: &str) -> Result<Self, CertificateIdError> {
        let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        if raw.is_empty() || !raw.bytes().all(is_plain) {
            return Err(CertificateIdError);
        }
        Ok(Self(raw.to_owned()))
    }
}

impl From<EntryId> for CertificateId {
    fn from(id: EntryId) -> Self {
        Self(id.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AuthData(pub Extra);

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Scripts {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub before_request: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub after_response: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Scripts {
    pub fn is_empty(&self) -> bool {
        self.before_request.is_empty() && self.after_response.is_empty() && self.extra.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Environment {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<ImportSource>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportSource {
    pub kind: ImportKind,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ImportSource {
    pub fn key(&self) -> String {
        let path = self.path.replace('%', "%25").replace('#', "%23");
        match &self.group {
            Some(group) => format!("{path}#{group}"),
            None => path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::variable::VariableValue;

    const REQUEST_OF_A_NEWER_APP: &str = r#"{"pirap":1,"name":"Create","method":"POST","url":"{{base}}/orders/:id","params":[{"name":"a","value":"1","new":1}],"path_variables":[{"name":"id","value":"7"}],"headers":[{"name":"X-Debug","value":"1","enabled":false,"new":2}],"added_headers_off":["accept"],"auth":{"type":"future","n":{"deep":1}},"body":{"kind":"form_data","rows":[{"name":"a","value":"1","new":3},{"name":"b","file":"r.pdf","content_type":"application/pdf","new":4}],"new":5},"scripts":{"before_request":"x","new":6},"settings":{"http":"2","timeout_ms":5,"proxy":{"custom":{"url":"http://p:1","bypass":["a"],"new":7}},"use_cookies":true,"follow_redirects":true,"most_redirects":10,"keep_method":false,"send_auth_to_other_hosts":false,"drop_referer":false,"encode_url":true,"strict_http":false,"verify_tls":true,"client_certificate":{"pem":{"certificate":"c.pem","key":"k.pem","new":8}},"server_cipher_order":false,"tls_versions_off":["1.0"],"ciphers":[],"new":9},"docs":"d","new":10}"#;

    fn reread(kind: DocKind, text: &str) -> String {
        let document =
            Document::read_file(kind, &mut serde_json::Deserializer::from_str(text)).unwrap();
        assert_eq!(document.kind(), kind);
        written(&document)
    }

    fn written(document: &Document) -> String {
        let mut bytes = Vec::new();
        document
            .write_file(&mut serde_json::Serializer::new(&mut bytes))
            .unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn two_sources_never_share_a_key() {
        let key = |path: &str, group: Option<&str>| {
            let source = ImportSource {
                kind: crate::ImportKind::Dotenv,
                path: path.to_owned(),
                group: group.map(str::to_owned),
                extra: Extra::new(),
            };
            source.key()
        };
        assert_eq!(key("api/.env", None), "api/.env");
        assert_eq!(key("compose.yaml", Some("web")), "compose.yaml#web");
        let keys = [
            key("a#b", None),
            key("a", Some("b")),
            key("a", Some("b#c")),
            key("a#b", Some("c")),
            key("a%23b", None),
            key("a%2523b", None),
            key("a", None),
            key("a", Some("")),
        ];
        let different: std::collections::BTreeSet<&String> = keys.iter().collect();
        assert_eq!(different.len(), keys.len(), "{keys:?}");
    }

    #[test]
    fn fields_of_a_newer_app_survive_a_load_and_a_save() {
        for (kind, text) in [
            (
                DocKind::Workspace,
                r#"{"pirap":1,"name":"shop","header_sets":[{"name":"json","headers":[{"name":"Accept","value":"text/html","new":1}],"new":2}],"order":["collections/orders"],"new":3}"#,
            ),
            (
                DocKind::Globals,
                r#"{"pirap":1,"variables":[{"name":"a","secret":true,"new":1}],"new":2}"#,
            ),
            (
                DocKind::Collection,
                r#"{"pirap":1,"name":"Orders","auth":{"type":"future","n":{"deep":1}},"scripts":{"before_request":"x","new":1},"variables":[{"name":"a","value":""}],"order":["a.yaml","b"],"new":2}"#,
            ),
            (DocKind::Folder, r#"{"pirap":1,"scripts":{"new":1}}"#),
            (DocKind::Request, REQUEST_OF_A_NEWER_APP),
            (
                DocKind::Request,
                r#"{"pirap":1,"method":"POST","url":"","body":{"kind":"graphql","query":"{ a }","operation":"A","new":1}}"#,
            ),
            (
                DocKind::Request,
                r#"{"pirap":1,"method":"POST","url":"","body":{"kind":"raw","language":"xml","text":"<a/>","query":"kept","new":{"a":1}}}"#,
            ),
            (
                DocKind::Request,
                r#"{"pirap":1,"method":"POST","url":"","body":{"kind":"none","language":"xml","text":"<a/>","new":{"a":1}}}"#,
            ),
            (
                DocKind::Environment,
                r#"{"pirap":1,"name":"dev","variables":[{"name":"a","value":"1","new":[1,{"z":1,"a":2}]}],"sources":[{"kind":"dotenv","path":".env","new":true}],"new":{"z":1.5,"a":null}}"#,
            ),
        ] {
            assert_eq!(reread(kind, text), text);
        }
    }

    const GROUP_WITH_EVERY_FIELD: &str = r#"{"pirap":1,"name":"Orders","version":"1.10","docs":"How to *pay*","headers":[{"name":"X-Tenant","value":"{{tenant}}"},{"name":"Accept","value":"*/*","enabled":false,"new":1}],"presets":{"kind":"http","method":"POST","url":"{{base_url}}/","new":1},"proxy":{"custom":{"url":"http://p.test:3128","username":"ann","password":"{{pass}}","bypass":["localhost"]}},"client_certificates":[{"id":"c1","host":"*.partner.test","kind":"pem"},{"id":"c2","host":"pay.test:8443","enabled":false,"kind":"pfx","passphrase":"{{pass}}","new":1}],"variables":[{"name":"a","value":""}],"order":["a.yaml"],"new":2}"#;

    #[test]
    fn a_group_keeps_what_its_requests_take_from_it() {
        for kind in [DocKind::Collection, DocKind::Folder] {
            assert_eq!(reread(kind, GROUP_WITH_EVERY_FIELD), GROUP_WITH_EVERY_FIELD);
        }
        let mut read = serde_json::Deserializer::from_str(GROUP_WITH_EVERY_FIELD);
        let document = Document::read_file(DocKind::Collection, &mut read).unwrap();
        let group = document.group().unwrap();
        assert_eq!(group.version, "1.10");
        assert_eq!(group.docs, "How to *pay*");
        assert!(group.headers[0].enabled && !group.headers[1].enabled);
        assert_eq!(group.presets.kind, Some(RequestKind::Http));
        assert_eq!(group.presets.method.as_deref(), Some("POST"));
        assert_eq!(group.proxy.server().unwrap().username, "ann");
        let [first, second] = group.client_certificates.as_slice() else {
            panic!("two certificates");
        };
        assert_eq!((first.kind, first.enabled), (CertificateKind::Pem, true));
        assert_eq!((second.kind, second.enabled), (CertificateKind::Pfx, false));
        assert!(group.extra.contains_key("new"));
    }

    #[test]
    fn a_group_written_by_an_older_app_gets_no_new_line() {
        let text = r#"{"pirap":1,"name":"Orders","auth":{"type":"none"},"variables":[{"name":"a","value":"1"}]}"#;
        for kind in [DocKind::Collection, DocKind::Folder] {
            assert_eq!(reread(kind, text), text);
        }
        assert_eq!(Group::default().proxy, ProxyChoice::Inherit);
    }

    #[test]
    fn a_certificate_of_a_group_has_no_place_for_a_path() {
        let row = CertificateRow::new(CertificateId::parse("c1").unwrap(), CertificateKind::Pem);
        let written = serde_json::to_value(&row).unwrap();
        let fields: Vec<&String> = written.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["id", "host", "kind"]);
        for id in ["", "a/b", "a b", "ก", "../x"] {
            assert!(CertificateId::parse(id).is_err(), "{id:?}");
        }
    }

    #[test]
    fn a_request_typed_by_hand_in_yaml_keeps_its_characters() {
        struct RequestFile(Document);
        impl<'de> Deserialize<'de> for RequestFile {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                Document::read_file(DocKind::Request, deserializer).map(Self)
            }
        }
        let text = "pirap: 1\nurl: http://localhost/a\nheaders:\n- name: X-Version\n  value: 1.10\nbody:\n  kind: form_data\n  rows:\n  - name: qty\n    value: 3000\n  - name: gift\n    value: no\n";
        let RequestFile(Document::Request(request)) = serde_saphyr::from_str(text).unwrap() else {
            panic!("a request is read as a request");
        };
        assert_eq!(request.method, "GET");
        assert_eq!(request.headers[0].value, "1.10");
        let crate::request::Body::FormData { rows, .. } = &request.body else {
            panic!("{:?}", request.body);
        };
        let values: Vec<_> = rows.iter().map(|row| row.value.clone()).collect();
        let expected = ["3000", "no"].map(|text| crate::request::FormValue::Value(text.into()));
        assert_eq!(values, expected);
    }

    struct EnvironmentFile(Document);

    impl Serialize for EnvironmentFile {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            self.0.write_file(serializer)
        }
    }

    impl<'de> Deserialize<'de> for EnvironmentFile {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            Document::read_file(DocKind::Environment, deserializer).map(Self)
        }
    }

    #[test]
    fn a_value_typed_by_hand_in_yaml_keeps_its_characters() {
        let text = "pirap: 1\nname: dev\nvariables:\n- name: version\n  value: 1.10\n- name: port\n  value: 3000\n- name: country\n  value: no\n";
        let file: EnvironmentFile = serde_saphyr::from_str(text).unwrap();
        let written = serde_saphyr::to_string(&file).unwrap();
        assert!(written.starts_with("pirap: 1\nname: dev\n"));
        let again: EnvironmentFile = serde_saphyr::from_str(&written).unwrap();
        for document in [&file.0, &again.0] {
            let values: Vec<_> = document.variables().iter().map(|v| &v.value).collect();
            let expected = ["1.10", "3000", "no"].map(|v| VariableValue::Plain(v.to_owned()));
            assert_eq!(values, expected.iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn an_empty_file_body_is_a_valid_document() {
        assert_eq!(
            reread(DocKind::Environment, "{}"),
            r#"{"pirap":1,"variables":[]}"#
        );
        assert_eq!(reread(DocKind::Collection, "{}"), r#"{"pirap":1}"#);
    }

    #[test]
    fn a_kind_of_a_later_phase_is_refused() {
        for kind in [DocKind::Flow, DocKind::Layout, DocKind::Nft] {
            assert!(!Document::is_supported(kind));
            let read = Document::read_file(kind, &mut serde_json::Deserializer::from_str("{}"));
            assert!(read.is_err());
        }
    }

    #[test]
    fn the_format_number_is_never_written_twice() {
        let globals = Globals {
            extra: Extra::from([("pirap".to_owned(), 7.into())]),
            ..Globals::default()
        };
        let mut bytes = Vec::new();
        let write =
            Document::Globals(globals).write_file(&mut serde_json::Serializer::new(&mut bytes));
        assert!(write.is_err());
    }

    #[test]
    fn a_document_without_a_name_is_called_by_its_file() {
        let path: DocPath = "environments/dev.yaml".parse().unwrap();
        let mut environment = Environment::default();
        assert_eq!(
            Document::Environment(environment.clone()).title(&path),
            "dev"
        );
        environment.name = "Dev / local".to_owned();
        assert_eq!(
            Document::Environment(environment).title(&path),
            "Dev / local"
        );
    }

    #[test]
    fn a_certificate_row_is_for_its_host_over_https_only() {
        let is_for = |host: &str, url: &str| {
            let id = CertificateId::parse("c1").unwrap();
            let row = CertificateRow {
                host: host.to_owned(),
                ..CertificateRow::new(id, CertificateKind::Pem)
            };
            row.is_for(&Address::of(url).unwrap())
        };
        for (host, url) in [
            (" Pay.Test ", "https://pay.test/x"),
            ("pay.test", "https://PAY.test.:8443"),
            ("pay.test:8443", "https://pay.test:8443"),
            ("pay.test:443", "https://pay.test"),
            ("*.pay.test", "https://a.b.pay.test"),
            ("*.pay.test:1", "https://a.pay.test:1"),
            ("[::1]", "https://[::1]:9"),
        ] {
            assert!(is_for(host, url), "{host} {url}");
        }
        for (host, url) in [
            ("pay.test", "http://pay.test"),
            ("pay.test", "https://a.pay.test"),
            ("pay.test", "https://pay.test.evil.test"),
            ("pay.test:8443", "https://pay.test"),
            ("pay.test:443", "https://pay.test:8443"),
            ("*.pay.test", "https://pay.test"),
            ("*.pay.test", "https://notpay.test"),
            ("*", "https://pay.test"),
            ("", "https://pay.test"),
            ("{{host}}", "https://pay.test"),
        ] {
            assert!(!is_for(host, url), "{host} {url}");
        }
    }
}
