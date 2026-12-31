use openssl::bn::BigNum;
use openssl::ec::{EcGroup, EcKey};
use openssl::nid::Nid;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::symm::Cipher;
use pirap_domain::request::{JwtAlgorithm, JwtBearer, Place};

use super::support::jwt::{self as checker, Key};
use super::*;
use crate::auth::encoding::{base64_url, from_base64};
use crate::auth::jwt::signature;

fn login(algorithm: JwtAlgorithm, key: &str) -> JwtBearer {
    JwtBearer {
        algorithm,
        secret: secret(key),
        secret_is_base64: false,
        payload: "{\"sub\":\"1234567890\",\"name\":\"John Doe\",\"iat\":1516239022}".to_owned(),
        headers: "{}".to_owned(),
        prefix: "Bearer".to_owned(),
        place: Place::Header,
        query_name: "token".to_owned(),
    }
}

fn get(body: &Memory) -> Unsigned<'_> {
    request("GET", "http://api.test/a", &[], body)
}

fn rsa_key(bits: u32) -> PKey<Private> {
    PKey::from_rsa(Rsa::generate(bits).unwrap()).unwrap()
}

fn curve_key(curve: Nid) -> EcKey<Private> {
    EcKey::generate(&EcGroup::from_curve_name(curve).unwrap()).unwrap()
}

fn text(pem: Vec<u8>) -> String {
    String::from_utf8(pem).unwrap()
}

#[test]
fn hs256_matches_rfc_7515_a_1() {
    let key =
        "AyM1SysPpbyDfgZld3umj1qzKObwVMkoqQ-EstJQLr_T-1qS0gZH75aKtMN3Yj0iPS4hcgUuTwjAzZr1Z9CAow";
    let login = JwtBearer {
        secret_is_base64: true,
        ..login(JwtAlgorithm::Hs256, key)
    };
    let payload =
        "{\"iss\":\"joe\",\r\n \"exp\":1300819380,\r\n \"http://example.com/is_root\":true}";
    let message = format!(
        "{}.{}",
        base64_url(b"{\"typ\":\"JWT\",\r\n \"alg\":\"HS256\"}"),
        base64_url(payload.as_bytes())
    );
    assert_eq!(
        base64_url(&signature(&login, message.as_bytes()).unwrap()),
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    );
}

#[test]
fn rs256_matches_rfc_7515_a_2() {
    let number = |text: &str| BigNum::from_slice(&from_base64(text).unwrap()).unwrap();
    let p = number(
        "4BzEEOtIpmVdVEZNCqS7baC4crd0pqnRH_5IB3jw3bcxGn6QLvnEtfdUdiYrqBdss1l58BQ3KhooKeQTa9AB0Hw_Py5PJdTJNPY8cQn7ouZ2KKDcmnPGBY5t7yLc1QlQ5xHdwW1VhvKn-nXqhJTBgIPgtldC-KDV5z-y2XDwGUc",
    );
    let q = number(
        "uQPEfgmVtjL0Uyyx88GZFF1fOunH3-7cepKmtH4pxhtCoHqpWmT8YAmZxaewHgHAjLYsp1ZSe7zFYHj7C6ul7TjeLQeZD_YwD66t62wDmpe_HlB-TnBA-njbglfIsRLtXlnDzQkv5dTltRJ11BKBBypeeF6689rjcJIDEz9RWdc",
    );
    let e = BigNum::from_u32(65537).unwrap();
    let mut context = openssl::bn::BigNumContext::new().unwrap();
    let one = BigNum::from_u32(1).unwrap();
    let (p1, q1) = (&p - &one, &q - &one);
    let mut inverse = |of: &BigNum, by: &BigNum| {
        let mut result = BigNum::new().unwrap();
        result.mod_inverse(of, by, &mut context).unwrap();
        result
    };
    let d = inverse(&e, &(&p1 * &q1));
    let (d_of_p, d_of_q) = (inverse(&e, &p1), inverse(&e, &q1));
    let q_of_p = inverse(&q, &p);
    let key = Rsa::from_private_components(&p * &q, e, d, p, q, d_of_p, d_of_q, q_of_p).unwrap();
    let pem = text(key.private_key_to_pem().unwrap());
    let message = "eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ";
    assert_eq!(
        base64_url(&signature(&login(JwtAlgorithm::Rs256, &pem), message.as_bytes()).unwrap()),
        "cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw"
    );
}

#[test]
fn the_checker_accepts_the_es256_token_of_rfc_7515_a_3() {
    let number = |text: &str| BigNum::from_slice(&from_base64(text).unwrap()).unwrap();
    let key = EcKey::from_public_key_affine_coordinates(
        &EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap(),
        &number("f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU"),
        &number("x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0"),
    );
    let pem = key.unwrap().public_key_to_pem().unwrap();
    let token = "eyJhbGciOiJFUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ.DtEhU3ljbEg8L38VWAfUAqOyKAM6-Xx-F4GawxaepmXFCgfTjDxw5djxLa8ISlSApmWQxfKTUJqPP3-Kg6NU1Q";
    let read = checker::check_token(token, "ES256", Key::PublicPem(&pem)).unwrap();
    assert_eq!(read.payload["iss"], "joe");
}

#[test]
fn the_whole_token_matches_the_example_of_rfc_7519_libraries() {
    let body = Memory::default();
    let login = login(JwtAlgorithm::Hs256, "your-256-bit-secret");
    assert_eq!(
        header(Credentials::Jwt(login), get(&body)),
        "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"
    );
}

#[test]
fn every_algorithm_is_accepted_with_its_key_and_refused_with_another() {
    let body = Memory::default();
    let (rsa, other_rsa) = (rsa_key(2048), rsa_key(2048));
    for algorithm in JwtAlgorithm::ALL.iter().copied() {
        let name = algorithm.key();
        if name.starts_with("HS") {
            let received = signed(Credentials::Jwt(login(algorithm, "k1")), get(&body), &body);
            let check = |key: &[u8]| checker::check(&received, "Bearer", name, Key::Shared(key));
            assert!(check(b"k1").is_ok(), "{name}");
            assert!(check(b"k2").is_err(), "{name}");
            continue;
        }
        let curve = match algorithm {
            JwtAlgorithm::Es256 => Some(Nid::X9_62_PRIME256V1),
            JwtAlgorithm::Es384 => Some(Nid::SECP384R1),
            JwtAlgorithm::Es512 => Some(Nid::SECP521R1),
            _ => None,
        };
        let (key, other) = match curve {
            Some(curve) => (
                PKey::from_ec_key(curve_key(curve)).unwrap(),
                PKey::from_ec_key(curve_key(curve)).unwrap(),
            ),
            None => (rsa.clone(), other_rsa.clone()),
        };
        let mut pems = vec![key.private_key_to_pem_pkcs8().unwrap()];
        pems.extend(key.rsa().ok().map(|key| key.private_key_to_pem().unwrap()));
        pems.extend(
            key.ec_key()
                .ok()
                .map(|key| key.private_key_to_pem().unwrap()),
        );
        assert_eq!(pems.len(), 2);
        for pem in pems {
            let login = login(algorithm, &text(pem));
            let received = signed(Credentials::Jwt(login), get(&body), &body);
            let check = |key: &PKey<Private>| {
                let pem = key.public_key_to_pem().unwrap();
                checker::check(&received, "Bearer", name, Key::PublicPem(&pem)).map(|_| ())
            };
            assert_eq!(check(&key), Ok(()), "{name}");
            assert!(check(&other).is_err(), "{name}");
        }
    }
}

#[test]
fn headers_payload_prefix_and_the_query_are_as_typed() {
    let body = Memory::default();
    let typed = JwtBearer {
        secret_is_base64: true,
        headers: "{\"kid\":\"k-1\",\"alg\":\"none\",\"typ\":\"at+jwt\"}".to_owned(),
        payload: "  {\"n\": 12345678901234567890123}\n".to_owned(),
        prefix: "Token ".to_owned(),
        ..login(JwtAlgorithm::Hs512, "_-8=")
    };
    let key = Key::Shared(&[0xff, 0xef]);
    let received = signed(Credentials::Jwt(typed.clone()), get(&body), &body);
    let token = checker::check(&received, "Token", "HS512", key).unwrap();
    assert_eq!(token.header["kid"], "k-1");
    assert_eq!(token.header["typ"], "at+jwt");
    let raw = received.header("authorization").unwrap();
    let payload = raw.split('.').nth(1).unwrap();
    assert_eq!(
        from_base64(payload).unwrap(),
        b"{\"n\": 12345678901234567890123}"
    );

    let received = signed(
        Credentials::Jwt(JwtBearer {
            place: Place::Query,
            query_name: "jwt".to_owned(),
            ..typed.clone()
        }),
        get(&body),
        &body,
    );
    assert!(checker::check_query(&received, "jwt", "HS512", key).is_ok());
    assert_eq!(received.header("authorization"), None);

    let bare = header(
        Credentials::Jwt(JwtBearer {
            prefix: String::new(),
            ..typed
        }),
        get(&body),
    );
    assert!(checker::check_token(&bare, "HS512", key).is_ok());
}

#[test]
fn a_key_or_payload_that_cannot_be_used_is_refused_without_showing_it() {
    let rsa = rsa_key(2048);
    let locked = rsa
        .private_key_to_pem_pkcs8_passphrase(Cipher::aes_256_cbc(), b"hunter2")
        .unwrap();
    let old_locked = rsa
        .rsa()
        .unwrap()
        .private_key_to_pem_passphrase(Cipher::aes_256_cbc(), b"hunter2")
        .unwrap();
    let rsa = text(rsa.private_key_to_pem_pkcs8().unwrap());
    let small = text(rsa_key(1024).private_key_to_pem_pkcs8().unwrap());
    let curve = text(curve_key(Nid::SECP384R1).private_key_to_pem().unwrap());
    let has_passphrase = "the private key has a passphrase, use a key without one";
    let is_no_key = "the private key is not a PEM key in PKCS#1, PKCS#8 or SEC1";
    for (algorithm, key, reason) in [
        (JwtAlgorithm::Rs256, text(locked), has_passphrase),
        (JwtAlgorithm::Rs256, text(old_locked), has_passphrase),
        (JwtAlgorithm::Rs256, "hunter2".to_owned(), is_no_key),
        (
            JwtAlgorithm::Rs256,
            " ".to_owned(),
            "there is no private key",
        ),
        (JwtAlgorithm::Rs256, curve.clone(), "RS256 needs an RSA key"),
        (JwtAlgorithm::Es256, curve, "ES256 needs a P-256 key"),
        (JwtAlgorithm::Es512, rsa, "ES512 needs a P-521 key"),
        (JwtAlgorithm::Ps512, small, "PS512 needs a longer RSA key"),
        (
            JwtAlgorithm::Hs256,
            String::new(),
            "the JWT secret is empty",
        ),
    ] {
        assert_eq!(refusal(Credentials::Jwt(login(algorithm, &key))), reason);
    }
    let bad = |change: fn(&mut JwtBearer)| {
        let mut login = login(JwtAlgorithm::Hs256, "hunter*2");
        change(&mut login);
        refusal(Credentials::Jwt(login))
    };
    assert_eq!(
        bad(|login| login.secret_is_base64 = true),
        "the JWT secret is not Base64"
    );
    assert_eq!(
        bad(|login| login.payload = "{\"a\": hunter2}".to_owned()),
        "the JWT payload is not JSON at line 1, column 7"
    );
    assert_eq!(
        bad(|login| login.payload = "[\"hunter2\"]".to_owned()),
        "the JWT payload is not a JSON object"
    );
    assert_eq!(
        bad(|login| login.headers = "\"hunter2\"".to_owned()),
        "the JWT headers is not a JSON object"
    );
}
