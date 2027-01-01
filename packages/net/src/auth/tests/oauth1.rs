use openssl::pkey::PKey;
use openssl::rsa::Rsa;
use pirap_domain::request::{OAuth1, OAuth1Method, Place};

use super::support::oauth1::{Secrets, check};
use super::*;
use crate::auth::oauth1::base_string;

const WIKI_KEY: &str = "-----BEGIN PRIVATE KEY-----
MIICdgIBADANBgkqhkiG9w0BAQEFAASCAmAwggJcAgEAAoGBALRiMLAh9iimur8V
A7qVvdqxevEuUkW4K+2KdMXmnQbG9Aa7k7eBjK1S+0LYmVjPKlJGNXHDGuy5Fw/d
7rjVJ0BLB+ubPK8iA/Tw3hLQgXMRRGRXXCn8ikfuQfjUS1uZSatdLB81mydBETlJ
hI6GH4twrbDJCR2Bwy/XWXgqgGRzAgMBAAECgYBYWVtleUzavkbrPjy0T5FMou8H
X9u2AC2ry8vD/l7cqedtwMPp9k7TubgNFo+NGvKsl2ynyprOZR1xjQ7WgrgVB+mm
uScOM/5HVceFuGRDhYTCObE+y1kxRloNYXnx3ei1zbeYLPCHdhxRYW7T0qcynNmw
rn05/KO2RLjgQNalsQJBANeA3Q4Nugqy4QBUCEC09SqylT2K9FrrItqL2QKc9v0Z
zO2uwllCbg0dwpVuYPYXYvikNHHg+aCWF+VXsb9rpPsCQQDWR9TT4ORdzoj+Nccn
qkMsDmzt0EfNaAOwHOmVJ2RVBspPcxt5iN4HI7HNeG6U5YsFBb+/GZbgfBT3kpNG
WPTpAkBI+gFhjfJvRw38n3g/+UeAkwMI2TJQS4n8+hid0uus3/zOjDySH3XHCUno
cn1xOJAyZODBo47E+67R4jV1/gzbAkEAklJaspRPXP877NssM5nAZMU0/O/NGCZ+
3jPgDUno6WbJn5cqm8MqWhW1xGkImgRk+fkDBquiq4gPiT898jusgQJAd5Zrr6Q8
AO/0isr/3aa6O6NLQxISLKcPDk2NOccAfS/xOtfOz4sJYM3+Bs4Io9+dZGSDCA54
Lw03eHTNQghS0A==
-----END PRIVATE KEY-----";

fn login(method: OAuth1Method) -> OAuth1 {
    OAuth1 {
        method,
        consumer_key: "dpf43f3p2l4k3l03".to_owned(),
        consumer_secret: secret("kd94hf93k423kf44"),
        private_key: secret(""),
        token: String::new(),
        token_secret: secret(""),
        place: Place::Header,
        callback: String::new(),
        verifier: String::new(),
        timestamp: None,
        nonce: String::new(),
        version: String::new(),
        realm: String::new(),
        adds_body_hash: false,
        signs_empty_values: false,
        encodes_header: true,
    }
}

fn full(method: OAuth1Method) -> OAuth1 {
    OAuth1 {
        consumer_secret: secret("c&s"),
        token: "tok/1".to_owned(),
        token_secret: secret("t s"),
        callback: "http://me.test/cb?a=1&b=ส้ม".to_owned(),
        version: "1.0".to_owned(),
        realm: "a \"realm\"".to_owned(),
        ..login(method)
    }
}

const SECRETS: Secrets<'_> = Secrets {
    consumer: "c&s",
    token: "t s",
    public_pem: b"",
};

#[test]
fn the_three_steps_match_rfc_5849_section_1_2() {
    let body = Memory::default();
    let base = login(OAuth1Method::HmacSha1);
    let steps = [
        (
            "POST",
            "https://photos.example.net/initiate",
            OAuth1 {
                realm: "Photos".to_owned(),
                timestamp: Some(137_131_200),
                nonce: "wIjqoS".to_owned(),
                callback: "http://printer.example.com/ready".to_owned(),
                ..base.clone()
            },
            "74KNZJeDHnMBp0EMJ9ZHt%2FXKycU%3D",
        ),
        (
            "POST",
            "https://photos.example.net/token",
            OAuth1 {
                token: "hh5s93j4hdidpola".to_owned(),
                token_secret: secret("hdhd0244k9j7ao03"),
                timestamp: Some(137_131_201),
                nonce: "walatlh".to_owned(),
                verifier: "hfdp7dh39dks9884".to_owned(),
                ..base.clone()
            },
            "gKgrFCywp7rO0OXSjdot%2FIHF7IU%3D",
        ),
        (
            "GET",
            "http://photos.example.net/photos?file=vacation.jpg&size=original",
            OAuth1 {
                token: "nnch734d00sl2jdk".to_owned(),
                token_secret: secret("pfkkdhi9sl3r4s00"),
                timestamp: Some(137_131_202),
                nonce: "chapoH".to_owned(),
                ..base.clone()
            },
            "MdpQcU8iPSUjWoN%2FUDMsK2sui9I%3D",
        ),
    ];
    for (method, url, login, signature) in steps {
        let value = header(Credentials::OAuth1(login), request(method, url, &[], &body));
        assert!(
            value.ends_with(&format!("oauth_signature=\"{signature}\"")),
            "{url} {value}"
        );
    }
}

#[test]
fn the_text_to_sign_matches_rfc_5849_section_3_4_1_1() {
    let body = Memory::default();
    let url = "http://EXAMPLE.COM:80/request?b5=%3D%253D&a3=a&c%40=&a2=r%20b";
    let request = request("post", url, &[], &body);
    let values = [
        ("oauth_consumer_key", "9djdj82h48djs9d2"),
        ("oauth_token", "kkk9d7dh3k39sjv7"),
        ("oauth_signature_method", "HMAC-SHA1"),
        ("oauth_timestamp", "137131201"),
        ("oauth_nonce", "7d8f3e4a"),
    ]
    .map(|(name, value)| (name, value.to_owned()));
    let form = [("c2", ""), ("a3", "2 q")].map(|(name, value)| (name.into(), value.into()));
    assert_eq!(
        base_string(&request, &values, form.to_vec()),
        "POST&http%3A%2F%2Fexample.com%2Frequest&a2%3Dr%2520b%26a3%3D2%2520q%26a3%3Da%26b5%3D%253D%25253D%26c%2540%3D%26c2%3D%26oauth_consumer_key%3D9djdj82h48djs9d2%26oauth_nonce%3D7d8f3e4a%26oauth_signature_method%3DHMAC-SHA1%26oauth_timestamp%3D137131201%26oauth_token%3Dkkk9d7dh3k39sjv7"
    );
}

#[test]
fn rsa_sha1_matches_the_test_case_of_the_oauth_wiki() {
    let body = Memory::default();
    let url = "http://photos.example.net/photos?file=vacaction.jpg&size=original";
    let value = header(
        Credentials::OAuth1(OAuth1 {
            private_key: secret(WIKI_KEY),
            timestamp: Some(1_196_666_512),
            nonce: "13917289812797014437".to_owned(),
            version: "1.0".to_owned(),
            encodes_header: false,
            ..login(OAuth1Method::RsaSha1)
        }),
        request("GET", url, &[], &body),
    );
    let signature = "jvTp/wX1TYtByB1m+Pbyo0lnCOLIsyGCH7wke8AUs3BpnwZJtAuEJkvQL2/9n4s5wUmUl4aCI4BwpraNx4RtEXMe5qg5T1LVTGliMRpKasKsW//e+RinhejgCuzoH26dyF8iY2ZZ/5D1ilgeijhV/vBka5twt399mXwaYdCwFYE=";
    assert!(
        value.ends_with(&format!("oauth_signature=\"{signature}\"")),
        "{value}"
    );
}

#[test]
fn every_method_is_accepted_by_the_checker_in_both_places() {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let public = key.public_key_to_pem().unwrap();
    let other = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let other = other.public_key_to_pem().unwrap();
    let pem = String::from_utf8(key.private_key_to_pem_pkcs8().unwrap()).unwrap();
    let form = Memory::form("c2=&a3=2+q%26", &[("c2", ""), ("a3", "2 q&")]);
    let typed_form = Memory::text(FORM, "c2=&a3=2+q%26");
    let json = Memory::text("application/json", "{}");
    for method in OAuth1Method::ALL.iter().copied() {
        for place in [Place::Header, Place::Query] {
            for (body, adds_body_hash) in [(&form, true), (&typed_form, false), (&json, true)] {
                let login = OAuth1 {
                    place,
                    adds_body_hash,
                    private_key: secret(&pem),
                    ..full(method)
                };
                let url = "https://api.test:8443/a%20b/c?x=1+2&x=%2B&empty";
                let post = request("POST", url, &[], body);
                let received = signed(Credentials::OAuth1(login), post, body);
                let with = |consumer, public_pem| Secrets {
                    consumer,
                    public_pem,
                    ..SECRETS
                };
                let right = |received: &Received| check(received, with("c&s", &public));
                assert_eq!(right(&received), Ok(()), "{}", method.key());
                assert_eq!(
                    received.header("authorization").is_some(),
                    place == Place::Header
                );
                assert!(check(&received, with("other", &other)).is_err());
                if method != OAuth1Method::Plaintext {
                    refuses_another_path(&received, right);
                    refuses_another_body(&received, right);
                }
            }
        }
    }
}

#[test]
fn the_body_hash_is_the_hash_of_the_body() {
    let body = Memory::text("text/plain", "Hello World!");
    let login = OAuth1 {
        adds_body_hash: true,
        ..full(OAuth1Method::HmacSha1)
    };
    let received = signed(
        Credentials::OAuth1(login),
        request("PUT", "http://api.test/a", &[], &body),
        &body,
    );
    let value = received.header("authorization").unwrap();
    assert!(value.contains("oauth_body_hash=\"Lve95gjOVATpfV8EL5X4nxwjKHE%3D\""));
}

#[test]
fn empty_values_the_realm_and_the_encoding_follow_the_switches() {
    let body = Memory::default();
    let get = || request("GET", "http://api.test/a", &[], &body);
    let quiet = header(Credentials::OAuth1(login(OAuth1Method::HmacSha1)), get());
    for name in ["oauth_token", "oauth_version", "oauth_verifier", "realm"] {
        assert!(!quiet.contains(&format!("{name}=")), "{quiet}");
    }
    let empty = OAuth1 {
        consumer_secret: secret("c&s"),
        token_secret: secret("t s"),
        signs_empty_values: true,
        ..login(OAuth1Method::HmacSha256)
    };
    let received = signed(Credentials::OAuth1(empty), get(), &body);
    let value = received.header("authorization").unwrap();
    assert!(value.contains("oauth_token=\"\", "), "{value}");
    assert_eq!(check(&received, SECRETS), Ok(()));

    let encoded = header(Credentials::OAuth1(full(OAuth1Method::HmacSha1)), get());
    assert!(encoded.starts_with("OAuth realm=\"a \\\"realm\\\"\", oauth_consumer_key="));
    assert!(encoded.contains("oauth_token=\"tok%2F1\""), "{encoded}");
    assert!(encoded.contains("oauth_timestamp=\"1440938160\""));
    let plain = OAuth1 {
        encodes_header: false,
        ..full(OAuth1Method::HmacSha1)
    };
    let plain = header(Credentials::OAuth1(plain), get());
    assert!(plain.contains("oauth_token=\"tok/1\""), "{plain}");
}

#[test]
fn a_key_that_is_not_rsa_is_refused() {
    let reason = refusal(Credentials::OAuth1(login(OAuth1Method::RsaSha256)));
    assert_eq!(reason, "there is no private key");
}

#[test]
fn an_escape_that_is_not_utf_8_is_signed_as_it_is_sent() {
    let empty = Memory::default();
    let form = Memory::text(FORM, "name=caf%E9");
    let login = OAuth1 {
        consumer_key: "ck".to_owned(),
        consumer_secret: secret("cs"),
        timestamp: Some(1),
        nonce: "n".to_owned(),
        version: "1.0".to_owned(),
        ..login(OAuth1Method::HmacSha1)
    };
    let secrets = Secrets {
        consumer: "cs",
        token: "",
        public_pem: b"",
    };
    let sign = |method: &str, query: &str, body: &Memory| {
        let request = request(method, &format!("http://a.test/x{query}"), &[], body);
        signed(Credentials::OAuth1(login.clone()), request, body)
    };
    for (method, query, body, signature) in [
        (
            "GET",
            "?name=caf%E9",
            &empty,
            "PA%2F%2Ft6f2eTZ%2B9jrfY6Ef8yhnZKQ%3D",
        ),
        ("POST", "", &form, "A6WbBl6ilbsqZYFAkUqXRXZWwaE%3D"),
    ] {
        let received = sign(method, query, body);
        let value = received.header("authorization").unwrap();
        let wanted = format!("oauth_signature=\"{signature}\"");
        assert!(value.contains(&wanted), "{method} {value}");
        assert_eq!(check(&received, secrets), Ok(()));
    }

    let mut changed = sign("GET", "?name=caf%EF%BF%BD", &empty);
    changed.target = "/x?name=caf%E9".to_owned();
    assert!(check(&changed, secrets).is_err());
    let mut changed = sign("POST", "", &Memory::text(FORM, "name=caf%EF%BF%BD"));
    for body in [&b"name=caf%E9"[..], b"name=caf\xe9"] {
        changed.body = body.to_vec();
        assert!(check(&changed, secrets).is_err());
    }
    let raw = Memory {
        bytes: b"name=caf\xe9".to_vec(),
        ..Memory::text(FORM, "")
    };
    let received = sign("POST", "", &raw);
    let value = received.header("authorization").unwrap();
    assert!(value.contains("A6WbBl6ilbsqZYFAkUqXRXZWwaE%3D"), "{value}");
}
