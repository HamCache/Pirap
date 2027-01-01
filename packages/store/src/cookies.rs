use pirap_application::ports::{FileReaders, StoreError};
use pirap_domain::{Cookie, Cookies, DocPath, FormatVersion, SameSite, SecretValue, Timestamp};
use serde::{Deserialize, Serialize};

use crate::folder::WorkspaceFolder;
use crate::format::{current_text, unreadable};
use crate::yaml;

const FILE: &str = "cookies.secret";

#[derive(Serialize, Deserialize)]
struct CookiesFile {
    pirap: FormatVersion,
    #[serde(default)]
    cookies: Vec<CookieFields>,
}

#[derive(Serialize, Deserialize)]
struct CookieFields {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default)]
    value: String,
    domain: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    subdomains: bool,
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    secure: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    http_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    same_site: Option<String>,
    created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    private_to_scripts_of: Option<DocPath>,
}

impl From<&Cookie> for CookieFields {
    fn from(cookie: &Cookie) -> Self {
        Self {
            name: cookie.name.clone(),
            value: cookie.value.expose().to_owned(),
            domain: cookie.domain.clone(),
            subdomains: cookie.is_for_subdomains,
            path: cookie.path.clone(),
            expires: cookie.expires.map(Timestamp::as_millis),
            secure: cookie.is_secure,
            http_only: cookie.is_http_only,
            same_site: cookie.same_site.map(|site| site.key().to_owned()),
            created_at: cookie.created_at.as_millis(),
            private_to_scripts_of: cookie.private_to_scripts_of.clone(),
        }
    }
}

impl From<CookieFields> for Cookie {
    fn from(fields: CookieFields) -> Self {
        Self {
            name: fields.name,
            value: SecretValue::new(fields.value),
            domain: fields.domain,
            is_for_subdomains: fields.subdomains,
            path: fields.path,
            expires: fields.expires.map(Timestamp::from_millis),
            is_secure: fields.secure,
            is_http_only: fields.http_only,
            same_site: fields.same_site.as_deref().and_then(SameSite::from_key),
            created_at: Timestamp::from_millis(fields.created_at),
            private_to_scripts_of: fields.private_to_scripts_of,
        }
    }
}

fn parsed(bytes: &[u8]) -> Result<Cookies, StoreError> {
    let read: CookiesFile =
        yaml::read(current_text(FILE, bytes)?).map_err(|error| unreadable(FILE, error))?;
    let cookies = read.cookies.into_iter().map(Cookie::from).collect();
    Ok(Cookies::new(cookies))
}

pub(crate) fn load(folder: &WorkspaceFolder) -> Result<Cookies, StoreError> {
    let bytes = folder.read_private(FILE)?;
    bytes.map_or_else(|| Ok(Cookies::default()), |bytes| parsed(&bytes))
}

fn unreadable_copy(number: u32) -> String {
    format!("cookies.unreadable-{number}.secret")
}

pub(crate) fn change(
    folder: &WorkspaceFolder,
    change: &dyn Fn(&mut Cookies),
) -> Result<Cookies, StoreError> {
    let bytes = folder.read_private(FILE)?;
    let read = bytes.as_deref().map_or(Ok(Cookies::default()), parsed);
    let (before, broken) = match read {
        Ok(cookies) => (cookies, None),
        Err(StoreError::Parse { .. }) => (Cookies::default(), bytes),
        Err(error) => return Err(error),
    };
    let mut cookies = before.clone();
    change(&mut cookies);
    if cookies == before {
        return Ok(cookies);
    }
    if let Some(bytes) = broken {
        folder.keep_aside(unreadable_copy, &bytes)?;
    }
    if cookies.iter().next().is_none() {
        folder.remove(FILE)?;
        return Ok(cookies);
    }
    let text = yaml::write(&CookiesFile {
        pirap: FormatVersion::CURRENT,
        cookies: cookies.iter().map(CookieFields::from).collect(),
    })
    .map_err(|error| unreadable(FILE, error))?;
    folder.replace(FILE, text.as_bytes(), FileReaders::OnlyTheOwner)?;
    Ok(cookies)
}
