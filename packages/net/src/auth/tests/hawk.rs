use pirap_domain::request::{Hawk, HawkAlgorithm};

use super::support::hawk::check;
use super::*;

const README_KEY: &str = "werxhqb98rpaxn39848xrunpaw3489ruxnpa98w4rxn";

fn readme() -> Hawk {
    Hawk {
        id: "dh37fgj492je".to_owned(),
        key: secret(README_KEY),
        algorithm: HawkAlgorithm::Sha256,
        user: "Steve".to_owned(),
        nonce: "j4h3g2".to_owned(),
        ext: "some-app-ext-data".to_owned(),
        app: String::new(),
        dlg: String::new(),
        timestamp: Some(1_353_832_234),
        adds_payload_hash: false,
    }
}

#[test]
fn the_header_matches_the_readme_of_hawk() {
    let url = "http://example.com:8000/resource/1?b=1&a=2";
    let body = Memory::text("text/plain", "Thank you for flying Hawk");
    assert_eq!(
        header(Credentials::Hawk(readme()), request("GET", url, &[], &body)),
        "Hawk id=\"dh37fgj492je\", ts=\"1353832234\", nonce=\"j4h3g2\", \
         ext=\"some-app-ext-data\", mac=\"6R4rV5iE+NPoym+WwjeHzjAGXUtLNIxmo1vpMofpLAE=\""
    );
    let with_hash = Hawk {
        adds_payload_hash: true,
        ..readme()
    };
    assert_eq!(
        header(
            Credentials::Hawk(with_hash),
            request("POST", url, &[], &body)
        ),
        "Hawk id=\"dh37fgj492je\", ts=\"1353832234\", nonce=\"j4h3g2\", \
         hash=\"Yi9LfIIFRtBEPt74PVmbTF/xVAwPn7ub15ePICfgnuY=\", ext=\"some-app-ext-data\", \
         mac=\"aSe1DERmZuRl3pI36/9BdZmnErTw3sNzOOAUlfeKjVw=\""
    );
}

#[test]
fn the_header_matches_the_tests_of_hawk_with_sha1() {
    let body = Memory {
        bytes: b"something to write about".to_vec(),
        ..Memory::default()
    };
    let login = Hawk {
        id: "123456".to_owned(),
        key: secret("2983d45yun89q"),
        algorithm: HawkAlgorithm::Sha1,
        nonce: "Ygvqdz".to_owned(),
        ext: "Bazinga!".to_owned(),
        timestamp: Some(1_353_809_207),
        adds_payload_hash: true,
        ..readme()
    };
    let url = "http://example.net/somewhere/over/the/rainbow";
    assert_eq!(
        header(Credentials::Hawk(login), request("POST", url, &[], &body)),
        "Hawk id=\"123456\", ts=\"1353809207\", nonce=\"Ygvqdz\", \
         hash=\"bsvY3IfUllw6V5rvk4tStEvpBhE=\", ext=\"Bazinga!\", \
         mac=\"qbf1ZPG/r/e06F4ht+T77LXi5vw=\""
    );
}

#[test]
fn both_algorithms_are_accepted_by_the_checker() {
    let body = Memory::text("Application/JSON; charset=utf-8", "{\"a\":1}");
    for algorithm in HawkAlgorithm::ALL.iter().copied() {
        for (app, dlg) in [("", ""), ("app-1", ""), ("app-1", "dlg-1")] {
            let login = Hawk {
                algorithm,
                nonce: String::new(),
                timestamp: None,
                ext: "a \\ \"b\"".to_owned(),
                app: app.to_owned(),
                dlg: dlg.to_owned(),
                adds_payload_hash: true,
                ..readme()
            };
            let post = request("POST", "https://API.test/a%20b?c=%2F", &[], &body);
            let received = signed(Credentials::Hawk(login), post, &body);
            let right =
                |received: &Received| check(received, README_KEY, algorithm.key()).map(|_| ());
            refuses_another_path(&received, right);
            refuses_another_body(&received, right);
            assert!(check(&received, "other", algorithm.key()).is_err());
            let login = check(&received, README_KEY, algorithm.key()).unwrap();
            assert_eq!(login.timestamp, "1440938160");
            assert_eq!(login.nonce, "ab".repeat(16));
            assert_eq!(login.id, "dh37fgj492je");
            assert!(login.has_hash);
        }
    }
}

#[test]
fn an_empty_key_still_signs() {
    let body = Memory::default();
    let login = Hawk {
        key: secret(""),
        ..readme()
    };
    let get = request("GET", "http://api.test/", &[], &body);
    let received = signed(Credentials::Hawk(login), get, &body);
    assert!(check(&received, "", "sha256").is_ok());
}

#[test]
fn a_letter_that_hawk_cannot_carry_is_refused() {
    let login = Hawk {
        ext: "ส้ม".to_owned(),
        ..readme()
    };
    assert_eq!(
        refusal(Credentials::Hawk(login)),
        "Hawk takes only plain English letters, digits and signs in ext"
    );
}
