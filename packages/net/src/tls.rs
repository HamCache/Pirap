use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use openssl::error::ErrorStack;
use openssl::pkcs12::Pkcs12;
use openssl::pkey::{PKey, Private};
use openssl::provider::Provider;
use openssl::ssl::{
    SslConnector, SslConnectorBuilder, SslMethod, SslOptions, SslVerifyMode, SslVersion,
};
use openssl::x509::store::X509StoreBuilder;
use openssl::x509::verify::X509VerifyFlags;
use openssl::x509::{X509, X509VerifyResult};
use pirap_application::ports::{Certificate, SendError, SendSettings, TlsFacts};
use pirap_domain::request::{HttpChoice, TlsVersion};
use tokio_openssl::SslStream;

use crate::h1::AnyIo;

const HTTP_1: &[u8] = b"\x08http/1.1";
const HTTP_2: &[u8] = b"\x02h2";
const EITHER: &[u8] = b"\x02h2\x08http/1.1";
const TLS_1_3_SUITE: &str = "TLS_";

static OLD_ALGORITHMS: LazyLock<Option<Provider>> =
    LazyLock::new(|| Provider::try_load(None, "legacy", true).ok());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    http: HttpChoice,
    verify: bool,
    strict: bool,
    off: Vec<TlsVersion>,
    ciphers: Vec<String>,
    certificate: Option<(Certificate, Vec<Option<SystemTime>>)>,
}

impl Rules {
    pub fn of(settings: &SendSettings, http: HttpChoice, sends_the_certificate: bool) -> Self {
        let certificate = settings
            .client_certificate
            .clone()
            .filter(|_| sends_the_certificate)
            .map(|certificate| {
                let changed = files_of(&certificate).into_iter().map(changed_at).collect();
                (certificate, changed)
            });
        Self {
            http,
            verify: settings.verify_tls,
            strict: settings.strict_http,
            off: settings.tls_versions_off.clone(),
            ciphers: settings.ciphers.clone(),
            certificate,
        }
    }

    pub fn for_a_proxy(&self) -> Self {
        Self {
            http: HttpChoice::Http1,
            certificate: None,
            ..self.clone()
        }
    }
}

fn files_of(certificate: &Certificate) -> Vec<&Path> {
    match certificate {
        Certificate::Pem {
            certificate, key, ..
        } => vec![certificate, key],
        Certificate::Pfx { file, .. } => vec![file],
    }
}

fn changed_at(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

pub struct Secured {
    pub io: AnyIo,
    pub facts: TlsFacts,
    pub is_http_2: bool,
}

pub async fn secure(
    io: AnyIo,
    host: &str,
    rules: &Rules,
    roots: &[X509],
) -> Result<Secured, SendError> {
    let configured = connector(rules, roots)?
        .configure()
        .and_then(|configuration| configuration.into_ssl(host))
        .map_err(|error| SendError::Tls(reasons(&error)))?;
    let mut stream =
        SslStream::new(configured, io).map_err(|error| SendError::Tls(reasons(&error)))?;
    if let Err(error) = std::pin::Pin::new(&mut stream).connect().await {
        let checked = stream.ssl().verify_result();
        if rules.verify && checked != X509VerifyResult::OK {
            return Err(SendError::NotTrusted(checked.error_string().to_owned()));
        }
        return Err(match error.ssl_error() {
            Some(stack) => SendError::Tls(reasons(stack)),
            None => {
                SendError::Tls("the server closed the connection while it was set up".to_owned())
            }
        });
    }
    let ssl = stream.ssl();
    let is_http_2 = ssl.selected_alpn_protocol() == Some(b"h2");
    if rules.http == HttpChoice::Http2 && !is_http_2 {
        return Err(SendError::Tls(
            "the server does not offer HTTP/2".to_owned(),
        ));
    }
    let facts = TlsFacts {
        version: ssl.version_str().to_owned(),
        cipher: ssl
            .current_cipher()
            .map(|cipher| cipher.name().to_owned())
            .unwrap_or_default(),
        is_trusted: ssl.verify_result() == X509VerifyResult::OK,
    };
    Ok(Secured {
        io: Box::new(stream),
        facts,
        is_http_2,
    })
}

pub fn reasons(stack: &ErrorStack) -> String {
    let mut reasons: Vec<&str> = stack
        .errors()
        .iter()
        .filter_map(openssl::error::Error::reason)
        .collect();
    reasons.dedup();
    if reasons.is_empty() {
        "OpenSSL gave no reason".to_owned()
    } else {
        reasons.join(", ")
    }
}

fn connector(rules: &Rules, roots: &[X509]) -> Result<SslConnector, SendError> {
    let failed = |error: ErrorStack| SendError::Tls(reasons(&error));
    let mut builder = SslConnector::builder(SslMethod::tls_client()).map_err(failed)?;
    let mut store = X509StoreBuilder::new().map_err(failed)?;
    for root in roots {
        store.add_cert(root.clone()).map_err(failed)?;
    }
    store
        .set_flags(X509VerifyFlags::PARTIAL_CHAIN)
        .map_err(failed)?;
    builder.set_cert_store(store.build());
    builder.set_verify(if rules.verify {
        SslVerifyMode::PEER
    } else {
        SslVerifyMode::NONE
    });
    let protocols = match rules.http {
        HttpChoice::Automatic => EITHER,
        HttpChoice::Http1 => HTTP_1,
        HttpChoice::Http2 => HTTP_2,
    };
    builder.set_alpn_protos(protocols).map_err(failed)?;
    if !rules.strict {
        builder.set_options(SslOptions::IGNORE_UNEXPECTED_EOF);
    }
    choose_versions_and_ciphers(&mut builder, rules)?;
    if let Some((certificate, _)) = &rules.certificate {
        add_certificate(&mut builder, certificate)?;
    }
    Ok(builder.build())
}

fn choose_versions_and_ciphers(
    builder: &mut SslConnectorBuilder,
    rules: &Rules,
) -> Result<(), SendError> {
    let failed = |error: ErrorStack| SendError::Tls(reasons(&error));
    let (newest, older): (Vec<&str>, Vec<&str>) = rules
        .ciphers
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .partition(|name| name.starts_with(TLS_1_3_SUITE));
    let has_a_choice = !newest.is_empty() || !older.is_empty();
    let is_on = |version: TlsVersion| {
        let has_ciphers = match version {
            TlsVersion::V1_3 => !newest.is_empty(),
            TlsVersion::V1_0 | TlsVersion::V1_1 | TlsVersion::V1_2 => !older.is_empty(),
        };
        !rules.off.contains(&version) && (!has_a_choice || has_ciphers)
    };
    if !TlsVersion::ALL.into_iter().any(is_on) {
        return Err(SendError::Tls(
            "the settings leave no TLS version to use".to_owned(),
        ));
    }
    let is_old = is_on(TlsVersion::V1_0) || is_on(TlsVersion::V1_1);
    let level = if is_old { "@SECLEVEL=0" } else { "" };
    for name in newest.iter().chain(&older) {
        let is_a_name = name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
        let is_known = is_a_name
            && if name.starts_with(TLS_1_3_SUITE) {
                builder.set_ciphersuites(name).is_ok()
            } else {
                builder.set_cipher_list(name).is_ok()
            };
        if !is_known {
            return Err(SendError::Tls(format!("there is no cipher {name}")));
        }
    }
    let list = if older.is_empty() {
        "DEFAULT".to_owned()
    } else {
        older.join(":")
    };
    builder
        .set_cipher_list(&format!("{list}{level}"))
        .map_err(failed)?;
    if !newest.is_empty() {
        builder
            .set_ciphersuites(&newest.join(":"))
            .map_err(failed)?;
    }
    builder.clear_options(
        SslOptions::NO_TLSV1
            | SslOptions::NO_TLSV1_1
            | SslOptions::NO_TLSV1_2
            | SslOptions::NO_TLSV1_3,
    );
    builder
        .set_min_proto_version(Some(SslVersion::TLS1))
        .map_err(failed)?;
    builder.set_max_proto_version(None).map_err(failed)?;
    for version in TlsVersion::ALL {
        if !is_on(version) {
            builder.set_options(match version {
                TlsVersion::V1_0 => SslOptions::NO_TLSV1,
                TlsVersion::V1_1 => SslOptions::NO_TLSV1_1,
                TlsVersion::V1_2 => SslOptions::NO_TLSV1_2,
                TlsVersion::V1_3 => SslOptions::NO_TLSV1_3,
            });
        }
    }
    Ok(())
}

fn read_file(path: &Path) -> Result<Vec<u8>, SendError> {
    std::fs::read(path).map_err(|error| SendError::Unreadable {
        path: path.to_owned(),
        kind: error.kind(),
    })
}

fn unusable(path: &Path, reason: &str) -> SendError {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    SendError::BadCertificate(format!("{name}: {reason}"))
}

struct Identity {
    file: PathBuf,
    chain: Vec<X509>,
    key: PKey<Private>,
}

fn add_certificate(
    builder: &mut SslConnectorBuilder,
    certificate: &Certificate,
) -> Result<(), SendError> {
    let Identity { file, chain, key } = match certificate {
        Certificate::Pem {
            certificate,
            key,
            passphrase,
        } => from_pem(certificate, key, passphrase.expose())?,
        Certificate::Pfx { file, passphrase } => from_pfx(file, passphrase.expose())?,
    };
    let refused = |error: ErrorStack| unusable(&file, &reasons(&error));
    let mut chain = chain.into_iter();
    let own = chain
        .next()
        .ok_or_else(|| unusable(&file, "it holds no certificate"))?;
    builder.set_certificate(&own).map_err(refused)?;
    builder
        .set_private_key(&key)
        .map_err(|_| unusable(&file, "the key belongs to another certificate"))?;
    for issuer in chain {
        builder.add_extra_chain_cert(issuer).map_err(refused)?;
    }
    builder.check_private_key().map_err(refused)
}

fn from_pem(certificate: &Path, key: &Path, passphrase: &str) -> Result<Identity, SendError> {
    let chain = X509::stack_from_pem(&read_file(certificate)?)
        .map_err(|_| unusable(certificate, "it is not a PEM certificate"))?;
    let mut asked = false;
    let key_text = read_file(key)?;
    let read = PKey::private_key_from_pem_callback(&key_text, |space| {
        asked = true;
        let bytes = passphrase.as_bytes();
        let fits = space.get_mut(..bytes.len());
        Ok(fits.map_or(0, |space| {
            space.copy_from_slice(bytes);
            bytes.len()
        }))
    });
    let key = read.map_err(|_| {
        let reason = match (asked, passphrase.is_empty()) {
            (false, _) => "it is not a PEM key",
            (true, true) => "the key needs a passphrase",
            (true, false) => "the passphrase does not open the key",
        };
        unusable(key, reason)
    })?;
    Ok(Identity {
        file: certificate.to_owned(),
        chain,
        key,
    })
}

fn from_pfx(file: &Path, passphrase: &str) -> Result<Identity, SendError> {
    let _ = LazyLock::force(&OLD_ALGORITHMS);
    let sealed =
        Pkcs12::from_der(&read_file(file)?).map_err(|_| unusable(file, "it is not a PFX file"))?;
    if passphrase.contains('\0') {
        return Err(unusable(file, "the passphrase does not open it"));
    }
    let opened = sealed.parse2(passphrase).map_err(|_| {
        let reason = if passphrase.is_empty() {
            "it needs a passphrase"
        } else {
            "the passphrase does not open it"
        };
        unusable(file, reason)
    })?;
    let key = opened
        .pkey
        .ok_or_else(|| unusable(file, "it holds no key"))?;
    let chain = opened
        .cert
        .into_iter()
        .chain(opened.ca.into_iter().flatten())
        .collect();
    Ok(Identity {
        file: file.to_owned(),
        chain,
        key,
    })
}
