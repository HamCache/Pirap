use pirap_domain::request::{DigestAlgorithm, DigestLogin};

use super::support::digest::Challenge;
use super::*;

pub fn login(username: &str, password: &str) -> DigestLogin {
    DigestLogin {
        username: username.to_owned(),
        password: secret(password),
        never_retries: false,
        realm: String::new(),
        nonce: String::new(),
        algorithm: None,
        qop: String::new(),
        nonce_count: String::new(),
        client_nonce: String::new(),
        opaque: String::new(),
    }
}

fn challenge<'a>(
    nonce: &'a str,
    algorithm: Option<&'a str>,
    qop: Option<&'a str>,
) -> Challenge<'a> {
    Challenge {
        realm: "the \"shop\" \\ 1",
        nonce,
        algorithm,
        qop,
        opaque: Some("o=1, x"),
        is_stale: false,
    }
}

const AGAIN: Next = Next::SendAgain {
    on_the_same_connection: false,
};

fn answer_to(login: DigestLogin, url: &str, challenge: &str) -> String {
    let body = Memory::default();
    let mut request = request("GET", url, &[], &body);
    let mut signer = Signer::new(Credentials::Digest(login));
    signer.sign(&mut request, &NOON).unwrap();
    assert_eq!(on_the_wire(&request, &body).header("authorization"), None);
    let header = ("WWW-Authenticate".to_owned(), challenge.to_owned());
    assert_eq!(unauthorized(&mut signer, &header), AGAIN);
    signer.sign(&mut request, &NOON).unwrap();
    let received = on_the_wire(&request, &body);
    received.header("authorization").unwrap().to_owned()
}

#[test]
fn the_answer_matches_rfc_2617() {
    let login = DigestLogin {
        client_nonce: "0a4f113b".to_owned(),
        ..login("Mufasa", "Circle Of Life")
    };
    let answer = answer_to(
        login,
        "http://www.nowhere.org/dir/index.html",
        "Digest realm=\"testrealm@host.com\", qop=\"auth,auth-int\", \
         nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", opaque=\"5ccc069c403ebaf9f0171e9517f40e41\"",
    );
    assert_eq!(
        answer,
        "Digest username=\"Mufasa\", realm=\"testrealm@host.com\", \
         nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", uri=\"/dir/index.html\", qop=auth, \
         nc=00000001, cnonce=\"0a4f113b\", response=\"6629fae49393a05397450978507c4ef1\", \
         opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""
    );
}

#[test]
fn the_answer_matches_rfc_7616_with_md5_and_sha_256() {
    for (algorithm, response) in [
        ("MD5", "8ca523f5e9506fed4657c9700eebdbec"),
        (
            "SHA-256",
            "753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1",
        ),
    ] {
        let login = DigestLogin {
            client_nonce: "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ".to_owned(),
            ..login("Mufasa", "Circle of Life")
        };
        let challenge = format!(
            "Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", algorithm={algorithm}, \
             nonce=\"7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v\", \
             opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\""
        );
        let answer = answer_to(login, "http://www.example.org/dir/index.html", &challenge);
        let wanted = format!("response=\"{response}\"");
        assert!(answer.contains(&wanted), "{answer}");
    }
}

#[test]
fn the_answer_matches_the_corrected_example_of_rfc_7616_with_a_hidden_username() {
    let login = DigestLogin {
        client_nonce: "NTg6RKcb9boFIAS3KrFK9BGeh+iDa/sm6jUMp2wds69v".to_owned(),
        ..login("Jäsøn Doe", "Secret, or not?")
    };
    let answer = answer_to(
        login,
        "http://api.example.org/doe.json",
        "Digest realm=\"api@example.org\", qop=\"auth\", algorithm=SHA-512-256, \
         nonce=\"5TsQWLVdgBdmrQ0XsxbDODV+57QdFR34I9HAbC/RVvkK\", \
         opaque=\"HRPCssKJSGjCrkzDg8OhwpzCiGPChXYjwrI2QmXDnsOS\", charset=UTF-8, userhash=true",
    );
    for part in [
        "username=\"793263caabb707a56211940d90411ea4a575adeccb7e360aeb624ed06ece9b0b\"",
        "response=\"3798d4131c277846293534c3edc11bd8a5e4cdcbff78b05db9d95eeb1cec68a5\"",
        "userhash=true",
    ] {
        assert!(answer.contains(part), "{answer}");
    }
}

#[test]
fn every_algorithm_and_qop_is_accepted_by_the_checker() {
    let body = Memory::text("application/json", "{\"a\":1}");
    let algorithms = DigestAlgorithm::ALL.iter().map(|one| Some(one.key()));
    for algorithm in algorithms.chain([None]) {
        for qop in [Some("auth"), Some("auth-int"), None] {
            let asked = challenge("n1", algorithm, qop);
            let check = |received: &Received, password: &str| {
                asked.check(received, "me \"x\"", password).map(|_| ())
            };
            let mut request = request("POST", "https://api.test/a?b=%20c", &[], &body);
            let mut signer = Signer::new(Credentials::Digest(login("me \"x\"", "pw")));
            assert_eq!(unauthorized(&mut signer, &asked.header()), AGAIN);
            signer.sign(&mut request, &NOON).unwrap();
            let received = on_the_wire(&request, &body);
            refuses_another_path(&received, |received| check(received, "pw"));
            assert!(check(&received, "other").is_err());
            if qop == Some("auth-int") {
                refuses_another_body(&received, |received| check(received, "pw"));
            }
        }
    }
}

#[test]
fn a_nonce_is_counted_and_a_stale_one_is_replaced() {
    let body = Memory::default();
    let mut request = request("GET", "http://api.test/a", &[], &body);
    let mut signer = Signer::new(Credentials::Digest(login("me", "pw")));
    let first = challenge("n1", Some("MD5-sess"), Some("auth"));
    assert_eq!(unauthorized(&mut signer, &first.header()), AGAIN);
    let mut client_nonces = Vec::new();
    for (count, byte) in [("00000001", 1), ("00000002", 2)] {
        let moment = Moment {
            unix_millis: 0,
            random: [byte; 32],
        };
        signer.sign(&mut request, &moment).unwrap();
        let seen = first
            .check(&on_the_wire(&request, &body), "me", "pw")
            .unwrap();
        assert_eq!(seen.nonce_count.as_deref(), Some(count));
        client_nonces.push(seen.client_nonce);
        assert_eq!(signer.answer(302, &[]), Ok(Next::Done));
    }
    assert_eq!(client_nonces[0], client_nonces[1]);

    let second = challenge("n2", None, Some("auth"));
    assert_eq!(unauthorized(&mut signer, &second.header()), AGAIN);
    signer.sign(&mut request, &NOON).unwrap();
    let received = on_the_wire(&request, &body);
    let seen = second.check(&received, "me", "pw").unwrap();
    assert_eq!(seen.nonce_count.as_deref(), Some("00000001"));

    let third = Challenge {
        is_stale: true,
        ..challenge("n3", None, Some("auth"))
    };
    assert_eq!(unauthorized(&mut signer, &third.header()), AGAIN);
    signer.sign(&mut request, &NOON).unwrap();
    let received = on_the_wire(&request, &body);
    assert!(third.check(&received, "me", "pw").is_ok());
}

#[test]
fn a_wrong_password_is_tried_once_and_an_endless_stale_answer_ends() {
    let mut signer = Signer::new(Credentials::Digest(login("me", "pw")));
    let asked = challenge("n1", None, Some("auth"));
    assert_eq!(unauthorized(&mut signer, &asked.header()), AGAIN);
    let again = challenge("n2", None, Some("auth"));
    assert_eq!(unauthorized(&mut signer, &again.header()), Next::Done);

    let stale = Challenge {
        is_stale: true,
        ..asked
    };
    let answers = (0..20).take_while(|_| unauthorized(&mut signer, &stale.header()) == AGAIN);
    assert_eq!(answers.count(), 4);
}

#[test]
fn nothing_is_sent_again_when_the_user_says_so_or_nobody_asks_for_digest() {
    let mut signer = Signer::new(Credentials::Digest(DigestLogin {
        never_retries: true,
        ..login("me", "pw")
    }));
    let asked = challenge("n1", None, Some("auth"));
    assert_eq!(unauthorized(&mut signer, &asked.header()), Next::Done);

    let mut signer = Signer::new(Credentials::Digest(login("me", "pw")));
    for other in [
        "Basic realm=\"x\"",
        "Digest realm=\"x\"",
        "Digest realm=\"x\", nonce=\"n\", algorithm=SHA3",
        "Digest realm=\"x\", nonce=\"n\", qop=\"auth-conf\"",
    ] {
        let header = ("WWW-Authenticate".to_owned(), other.to_owned());
        assert_eq!(unauthorized(&mut signer, &header), Next::Done, "{other}");
    }
    let known = [
        (
            "WWW-Authenticate".to_owned(),
            "Digest realm=\"x\", nonce=\"n\", algorithm=SHA3".to_owned(),
        ),
        asked.header(),
    ];
    assert_eq!(signer.answer(401, &known), Ok(AGAIN));
}

#[test]
fn typed_values_are_sent_at_once_and_win_over_the_challenge() {
    let body = Memory::default();
    let typed = DigestLogin {
        never_retries: true,
        realm: "typed realm".to_owned(),
        nonce: "typed nonce".to_owned(),
        algorithm: Some(DigestAlgorithm::Sha256Session),
        qop: "auth-int".to_owned(),
        nonce_count: "0000002a".to_owned(),
        client_nonce: "typed client".to_owned(),
        opaque: "typed opaque".to_owned(),
        ..login("me", "pw")
    };
    let wanted = Challenge {
        realm: "typed realm",
        nonce: "typed nonce",
        algorithm: Some("SHA-256-sess"),
        qop: Some("auth-int"),
        opaque: Some("typed opaque"),
        is_stale: false,
    };
    let check = |request: &Unsigned<'_>| {
        let seen = wanted
            .check(&on_the_wire(request, &body), "me", "pw")
            .unwrap();
        assert_eq!(seen.nonce_count.as_deref(), Some("0000002a"));
        assert_eq!(seen.client_nonce.as_deref(), Some("typed client"));
        assert_eq!(seen.qop.as_deref(), Some("auth-int"));
    };
    let mut request = request("GET", "http://api.test/a", &[], &body);
    let mut signer = Signer::new(Credentials::Digest(typed.clone()));
    signer.sign(&mut request, &NOON).unwrap();
    check(&request);

    let mut signer = Signer::new(Credentials::Digest(DigestLogin {
        never_retries: false,
        ..typed
    }));
    let mut request = super::request("GET", "http://api.test/a", &[], &body);
    let asked = challenge("n1", Some("MD5"), Some("auth"));
    assert_eq!(unauthorized(&mut signer, &asked.header()), AGAIN);
    signer.sign(&mut request, &NOON).unwrap();
    check(&request);
}

#[test]
fn a_qop_that_does_not_exist_is_refused() {
    let typed = DigestLogin {
        realm: "r".to_owned(),
        nonce: "n".to_owned(),
        qop: "auth-conf".to_owned(),
        ..login("me", "hunter2")
    };
    let reason = refusal(Credentials::Digest(typed));
    assert_eq!(reason, "qop of Digest is auth or auth-int");
}

#[test]
fn a_typed_nonce_that_is_stale_gives_way_to_the_new_one_once() {
    let body = Memory::default();
    let typed = DigestLogin {
        realm: "the \"shop\" \\ 1".to_owned(),
        nonce: "old".to_owned(),
        opaque: "typed opaque".to_owned(),
        ..login("me", "pw")
    };
    let mut request = request("GET", "http://api.test/a", &[], &body);
    let mut signer = Signer::new(Credentials::Digest(typed));
    signer.sign(&mut request, &NOON).unwrap();
    let old = Challenge {
        opaque: Some("typed opaque"),
        ..challenge("old", None, None)
    };
    assert!(old.check(&on_the_wire(&request, &body), "me", "pw").is_ok());

    let fresh = Challenge {
        is_stale: true,
        ..challenge("fresh", None, Some("auth"))
    };
    assert_eq!(unauthorized(&mut signer, &fresh.header()), AGAIN);
    signer.sign(&mut request, &NOON).unwrap();
    let seen = fresh.check(&on_the_wire(&request, &body), "me", "pw");
    assert_eq!(seen.unwrap().nonce_count.as_deref(), Some("00000001"));
    assert_eq!(unauthorized(&mut signer, &fresh.header()), Next::Done);
}

#[test]
fn a_typed_nonce_without_a_realm_gives_way_once_too() {
    let typed = || {
        Signer::new(Credentials::Digest(DigestLogin {
            nonce: "old".to_owned(),
            ..login("me", "pw")
        }))
    };
    let stale = |nonce| Challenge {
        is_stale: true,
        ..challenge(nonce, None, Some("auth"))
    };
    let mut signer = typed();
    let first = challenge("n1", None, Some("auth"));
    assert_eq!(unauthorized(&mut signer, &first.header()), AGAIN);
    assert_eq!(unauthorized(&mut signer, &stale("n2").header()), AGAIN);
    let body = Memory::default();
    let mut request = request("GET", "http://api.test/a", &[], &body);
    signer.sign(&mut request, &NOON).unwrap();
    let received = on_the_wire(&request, &body);
    assert!(stale("n2").check(&received, "me", "pw").is_ok());
    assert_eq!(unauthorized(&mut signer, &stale("n3").header()), Next::Done);

    let the_same_nonce = stale("old").header();
    assert_eq!(unauthorized(&mut typed(), &the_same_nonce), Next::Done);
}
