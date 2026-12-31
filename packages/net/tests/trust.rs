#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::certificates::{
    AUTHORITY, CLIENT, Extras, Identity, Rules, acceptor, make, make_with, write_pem,
};
use common::{LONGEST_WAIT, Server, http, ok, order, send};
use openssl::pkcs12::Pkcs12;
use openssl::ssl::SslOptions;
use openssl::x509::X509;
use pirap_application::ports::{Answer, Certificate, SendError, Sender as _, StopSwitch};
use pirap_domain::SecretValue;
use pirap_net::{Http, System, SystemProxies};

const SOON: Duration = Duration::from_secs(1);
const HERE: Option<&[&str]> = Some(&["localhost", "127.0.0.1", "::1"]);

static BETWEEN: LazyLock<Identity> = LazyLock::new(|| {
    let extras = Extras {
        days: 30,
        names_its_use: false,
        is_authority: true,
    };
    make_with("Between", Some(&AUTHORITY), None, &extras)
});
static BELOW: LazyLock<Identity> = LazyLock::new(|| make("localhost", Some(&BETWEEN), HERE));
static WITHOUT_A_USE: LazyLock<Identity> = LazyLock::new(|| {
    let extras = Extras {
        days: 30,
        names_its_use: false,
        is_authority: false,
    };
    make_with("localhost", Some(&AUTHORITY), HERE, &extras)
});
static TOO_LONG: LazyLock<Identity> = LazyLock::new(|| {
    let extras = Extras {
        days: 900,
        names_its_use: true,
        is_authority: false,
    };
    make_with("localhost", Some(&AUTHORITY), HERE, &extras)
});

fn asked(rules: Rules) -> Result<Answer, SendError> {
    let server = Server::tls(acceptor(rules), |_| ok("in"));
    let answer = send(&http(), &order("GET", server.tls_url("/")));
    assert_eq!(server.seen().len(), usize::from(answer.is_ok()));
    answer
}

#[test]
fn a_certificate_that_macos_refuses_is_refused() {
    for identity in [&*WITHOUT_A_USE, &*TOO_LONG] {
        let refused = asked(Rules {
            identity,
            ..Rules::default()
        });
        assert!(
            matches!(refused, Err(SendError::NotTrusted(_))),
            "{refused:?}"
        );
    }
}

#[test]
fn a_chain_is_followed_only_when_the_server_sends_all_of_it() {
    for sends_it in [true, false] {
        let issuers = sends_it.then(|| BETWEEN.certificate.clone());
        let answer = asked(Rules {
            identity: &BELOW,
            issuers: issuers.into_iter().collect(),
            ..Rules::default()
        });
        assert_eq!(answer.is_ok(), sends_it, "{answer:?}");
    }
}

#[test]
fn a_cipher_without_a_certificate_or_without_encryption_is_refused() {
    let only_tls_1_2 = SslOptions::NO_TLSV1 | SslOptions::NO_TLSV1_1 | SslOptions::NO_TLSV1_3;
    let rules = Rules {
        off: only_tls_1_2,
        ciphers: Some("aNULL:eNULL:@SECLEVEL=0"),
        ..Rules::default()
    };
    let server = Server::tls(acceptor(rules), |_| ok("in"));
    for cipher in [
        "AECDH-AES256-SHA",
        "NULL-SHA256",
        "ECDHE-RSA-NULL-SHA",
        "TLS_SHA256_SHA256",
        "ALL",
        "aNULL",
    ] {
        let mut order = order("GET", server.tls_url("/"));
        order.settings.tls_versions_off = Vec::new();
        order.settings.ciphers = vec![cipher.to_owned()];
        for verify_tls in [true, false] {
            order.settings.verify_tls = verify_tls;
            let refused = send(&http(), &order);
            assert!(
                matches!(refused, Err(SendError::Tls(_))),
                "{cipher}: {refused:?}"
            );
        }
    }
    assert!(server.seen().is_empty());
}

struct Undecided {
    asked: Mutex<Sender<()>>,
    until: Mutex<Receiver<()>>,
}

impl System for Undecided {
    fn trusts(&self, _: &[X509], _: &str) -> Result<(), String> {
        self.asked.lock().unwrap().send(()).unwrap();
        let _ = self.until.lock().unwrap().recv_timeout(LONGEST_WAIT);
        Ok(())
    }

    fn proxies(&self) -> SystemProxies {
        SystemProxies::default()
    }
}

#[test]
fn stopping_works_while_macos_checks_the_certificate() {
    let server = Server::tls(acceptor(Rules::default()), |_| ok("in"));
    let (asked, is_asked) = mpsc::channel();
    let (_never, until) = mpsc::channel();
    let http = Http::on(Arc::new(Undecided {
        asked: Mutex::new(asked),
        until: Mutex::new(until),
    }))
    .unwrap();
    let (order, stop) = (order("GET", server.tls_url("/")), StopSwitch::default());
    thread::scope(|scope| {
        let sending = scope.spawn(|| http.send(&order, &stop));
        is_asked.recv_timeout(LONGEST_WAIT).unwrap();
        let stopped = Instant::now();
        stop.stop();
        assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
        assert!(stopped.elapsed() < SOON, "{:?}", stopped.elapsed());
    });
    assert!(server.seen().is_empty());
}

fn pfx(file: PathBuf) -> Certificate {
    Certificate::Pfx {
        file,
        passphrase: SecretValue::new("made-up-words"),
    }
}

fn pem(certificate: &Path, key: &Path) -> Certificate {
    Certificate::Pem {
        certificate: certificate.to_owned(),
        key: key.to_owned(),
        passphrase: SecretValue::new(""),
    }
}

#[test]
fn a_certificate_file_that_is_not_a_small_regular_file_is_refused() {
    let server = Server::tls(acceptor(Rules::default()), |_| ok("in"));
    let folder = tempfile::tempdir().unwrap();
    let (certificate, key) = write_pem(folder.path(), None);
    let pipe = folder.path().join("pipe");
    let made = Command::new("/usr/bin/mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    let large = folder.path().join("large.pem");
    let mut text = fs::read(&certificate).unwrap();
    text.resize(1024 * 1024 + 1, b'\n');
    fs::write(&large, text).unwrap();
    let refused = |certificate: Certificate| {
        let mut order = order("GET", server.tls_url("/"));
        order.settings.client_certificate = Some(certificate);
        order.settings.timeout = Some(Duration::from_secs(5));
        send(&http(), &order).unwrap_err()
    };
    for (path, kind) in [
        (&pipe, ErrorKind::InvalidInput),
        (&large, ErrorKind::FileTooLarge),
        (&folder.path().to_owned(), ErrorKind::IsADirectory),
    ] {
        let path = path.clone();
        for certificate in [
            pfx(path.clone()),
            pem(&path, &key),
            pem(&certificate, &path),
        ] {
            let path = path.clone();
            assert_eq!(refused(certificate), SendError::Unreadable { path, kind });
        }
    }
    assert!(server.seen().is_empty());
}

fn pfx_that_takes_long_to_open(folder: &Path) -> PathBuf {
    let sealed = Pkcs12::builder()
        .name("client")
        .pkey(&CLIENT.key)
        .cert(&CLIENT.certificate)
        .mac_iter(0x01_02_03)
        .build2("made-up-words")
        .unwrap();
    let mut bytes = sealed.to_der().unwrap();
    let rounds = [2, 3, 0x01, 0x02, 0x03];
    let at = bytes
        .windows(rounds.len())
        .rposition(|window| window == rounds)
        .unwrap();
    bytes[at + 2..at + 5].copy_from_slice(&[0x7f, 0xff, 0xff]);
    let file = folder.join("slow.pfx");
    fs::write(&file, bytes).unwrap();
    file
}

#[test]
fn stopping_works_while_a_client_certificate_is_opened() {
    let server = Server::tls(acceptor(Rules::default()), |_| ok("in"));
    let folder = tempfile::tempdir().unwrap();
    let mut order = order("GET", server.tls_url("/"));
    order.settings.client_certificate = Some(pfx(pfx_that_takes_long_to_open(folder.path())));
    let (http, stop) = (http(), StopSwitch::default());
    thread::scope(|scope| {
        let sending = scope.spawn(|| http.send(&order, &stop));
        thread::sleep(Duration::from_millis(200));
        assert!(!sending.is_finished());
        let stopped = Instant::now();
        stop.stop();
        assert_eq!(sending.join().unwrap(), Err(SendError::Stopped));
        assert!(stopped.elapsed() < SOON, "{:?}", stopped.elapsed());
    });
}
