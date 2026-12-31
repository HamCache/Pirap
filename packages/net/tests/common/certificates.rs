use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use openssl::asn1::Asn1Time;
use openssl::bn::{BigNum, MsbOption};
use openssl::hash::MessageDigest;
use openssl::pkcs12::Pkcs12;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::ssl::{
    AlpnError, SslAcceptor, SslMethod, SslOptions, SslVerifyMode, select_next_proto,
};
use openssl::symm::Cipher;
use openssl::x509::extension::{BasicConstraints, ExtendedKeyUsage, SubjectAlternativeName};
use openssl::x509::store::X509StoreBuilder;
use openssl::x509::{X509, X509NameBuilder};

pub struct Identity {
    pub certificate: X509,
    pub key: PKey<Private>,
}

pub static AUTHORITY: LazyLock<Identity> = LazyLock::new(|| make("Test Authority", None, None));
pub static STRANGER: LazyLock<Identity> = LazyLock::new(|| make("Strange Authority", None, None));
pub static LOCALHOST: LazyLock<Identity> = LazyLock::new(|| {
    make(
        "localhost",
        Some(&AUTHORITY),
        Some(&["localhost", "127.0.0.1"]),
    )
});
pub static ELSEWHERE: LazyLock<Identity> =
    LazyLock::new(|| make("elsewhere", Some(&AUTHORITY), Some(&["elsewhere.test"])));
pub static CLIENT: LazyLock<Identity> =
    LazyLock::new(|| make("client", Some(&AUTHORITY), Some(&["client.test"])));

pub fn make(name: &str, issuer: Option<&Identity>, places: Option<&[&str]>) -> Identity {
    make_with(
        name,
        issuer,
        places,
        &Extras {
            days: 30,
            names_its_use: true,
            is_authority: issuer.is_none(),
        },
    )
}

pub struct Extras {
    pub days: u32,
    pub names_its_use: bool,
    pub is_authority: bool,
}

pub fn make_with(
    name: &str,
    issuer: Option<&Identity>,
    places: Option<&[&str]>,
    extras: &Extras,
) -> Identity {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut subject = X509NameBuilder::new().unwrap();
    subject.append_entry_by_text("CN", name).unwrap();
    let subject = subject.build();
    let mut serial = BigNum::new().unwrap();
    serial.rand(120, MsbOption::MAYBE_ZERO, false).unwrap();
    let mut builder = X509::builder().unwrap();
    builder.set_version(2).unwrap();
    builder
        .set_serial_number(&serial.to_asn1_integer().unwrap())
        .unwrap();
    builder.set_subject_name(&subject).unwrap();
    builder.set_pubkey(&key).unwrap();
    builder
        .set_not_before(&Asn1Time::days_from_now(0).unwrap())
        .unwrap();
    builder
        .set_not_after(&Asn1Time::days_from_now(extras.days).unwrap())
        .unwrap();
    match issuer {
        Some(issuer) => builder
            .set_issuer_name(issuer.certificate.subject_name())
            .unwrap(),
        None => builder.set_issuer_name(&subject).unwrap(),
    }
    if extras.is_authority {
        let is_authority = BasicConstraints::new().critical().ca().build().unwrap();
        builder.append_extension(is_authority).unwrap();
    } else if extras.names_its_use {
        let mut uses = ExtendedKeyUsage::new();
        let uses = uses.server_auth().client_auth().build().unwrap();
        builder.append_extension(uses).unwrap();
    }
    if let Some(places) = places {
        let mut names = SubjectAlternativeName::new();
        for place in places {
            if place.parse::<std::net::IpAddr>().is_ok() {
                names.ip(place);
            } else {
                names.dns(place);
            }
        }
        let extension = names.build(&builder.x509v3_context(None, None)).unwrap();
        builder.append_extension(extension).unwrap();
    }
    let signer = issuer.map_or(&key, |issuer| &issuer.key);
    builder.sign(signer, MessageDigest::sha256()).unwrap();
    Identity {
        certificate: builder.build(),
        key,
    }
}

pub struct Rules {
    pub identity: &'static Identity,
    pub protocols: &'static [u8],
    pub asks_for_a_certificate: bool,
    pub off: SslOptions,
    pub ciphers: Option<&'static str>,
    pub issuers: Vec<X509>,
}

pub const HTTP_1: &[u8] = b"\x08http/1.1";
pub const HTTP_2: &[u8] = b"\x02h2";
pub const EITHER: &[u8] = b"\x02h2\x08http/1.1";

impl Default for Rules {
    fn default() -> Self {
        Self {
            identity: &LOCALHOST,
            protocols: HTTP_1,
            asks_for_a_certificate: false,
            off: SslOptions::empty(),
            ciphers: None,
            issuers: Vec::new(),
        }
    }
}

pub fn acceptor(rules: Rules) -> SslAcceptor {
    let mut builder = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls()).unwrap();
    builder
        .set_certificate(&rules.identity.certificate)
        .unwrap();
    builder.set_private_key(&rules.identity.key).unwrap();
    for issuer in rules.issuers {
        builder.add_extra_chain_cert(issuer).unwrap();
    }
    builder.clear_options(
        SslOptions::NO_TLSV1
            | SslOptions::NO_TLSV1_1
            | SslOptions::NO_TLSV1_2
            | SslOptions::NO_TLSV1_3,
    );
    builder
        .set_min_proto_version(Some(openssl::ssl::SslVersion::TLS1))
        .unwrap();
    builder
        .set_cipher_list(rules.ciphers.unwrap_or("ALL:@SECLEVEL=0"))
        .unwrap();
    builder.set_options(rules.off);
    let protocols = rules.protocols;
    builder.set_alpn_select_callback(move |_, offered| {
        select_next_proto(protocols, offered).ok_or(AlpnError::NOACK)
    });
    if rules.asks_for_a_certificate {
        let mut store = X509StoreBuilder::new().unwrap();
        store.add_cert(AUTHORITY.certificate.clone()).unwrap();
        builder.set_verify_cert_store(store.build()).unwrap();
        builder.set_verify(SslVerifyMode::PEER | SslVerifyMode::FAIL_IF_NO_PEER_CERT);
    }
    builder.build()
}

pub fn write_pem(folder: &Path, passphrase: Option<&str>) -> (PathBuf, PathBuf) {
    let certificate = folder.join("client.pem");
    let key = folder.join("client.key");
    let pem = CLIENT.certificate.to_pem().unwrap();
    std::fs::write(&certificate, pem).unwrap();
    let pem = match passphrase {
        Some(passphrase) => CLIENT
            .key
            .private_key_to_pem_pkcs8_passphrase(Cipher::aes_256_cbc(), passphrase.as_bytes()),
        None => CLIENT.key.private_key_to_pem_pkcs8(),
    };
    std::fs::write(&key, pem.unwrap()).unwrap();
    (certificate, key)
}

pub fn write_pfx(folder: &Path, passphrase: &str) -> PathBuf {
    let file = folder.join("client.pfx");
    let sealed = Pkcs12::builder()
        .name("client")
        .pkey(&CLIENT.key)
        .cert(&CLIENT.certificate)
        .build2(passphrase)
        .unwrap();
    std::fs::write(&file, sealed.to_der().unwrap()).unwrap();
    file
}

pub fn write_old_pfx(folder: &Path, passphrase: &str) -> PathBuf {
    let (certificate, key) = write_pem(folder, None);
    let file = folder.join("old.pfx");
    let made = Command::new("/usr/bin/openssl")
        .args(["pkcs12", "-export", "-certpbe", "PBE-SHA1-RC2-40"])
        .args(["-keypbe", "PBE-SHA1-3DES", "-passout"])
        .arg(format!("pass:{passphrase}"))
        .arg("-in")
        .arg(certificate)
        .arg("-inkey")
        .arg(key)
        .arg("-out")
        .arg(&file)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    file
}
