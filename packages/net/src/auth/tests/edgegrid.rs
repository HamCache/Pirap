use pirap_domain::request::EdgeGrid;

use super::support::edgegrid::Client;
use super::*;

const HOST: &str = "akaa-baseurl-xxxxxxxxxxx-xxxxxxxxxxxxx.luna.akamaiapis.net";
const CLIENT: Client<'_> = Client {
    access_token: "akab-access-token-xxx-xxxxxxxxxxxxxxxx",
    client_token: "akab-client-token-xxx-xxxxxxxxxxxxxxxx",
    client_secret: "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx=",
    headers_to_sign: &["X-Test1", "X-Test2", "X-Test3"],
    most_body_bytes: 2048,
};

fn login() -> EdgeGrid {
    EdgeGrid {
        access_token: secret(CLIENT.access_token),
        client_token: secret(CLIENT.client_token),
        client_secret: secret(CLIENT.client_secret),
        nonce: "nonce-xx-xxxx-xxxx-xxxx-xxxxxxxxxxxx".to_owned(),
        timestamp: "20140321T19:34:21+0000".to_owned(),
        base_url: String::new(),
        headers_to_sign: CLIENT
            .headers_to_sign
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        most_body_bytes: CLIENT.most_body_bytes,
    }
}

#[test]
fn the_signature_matches_the_test_data_of_akamai() {
    let text = |text: &str| Memory {
        bytes: text.as_bytes().to_vec(),
        ..Memory::default()
    };
    let (empty, small) = (text(""), text("datadatadatadatadatadatadatadata"));
    let (full, large) = (text(&"d".repeat(2048)), text(&"d".repeat(3000)));
    let put = text(&"P".repeat(30));
    let spaces = "     first-thing      second-thing";
    let three = [("X-Test2", "t2"), ("X-Test1", "t1"), ("X-Test3", "t3")];
    let extra = [
        three[1],
        three[0],
        three[2],
        ("X-Extra", "this won't be included"),
    ];
    let too_large = "6Q6PiTipLae6n4GsSIDTCJ54bEbHUBp+4MUXrbQCBoY=";
    for (method, path, headers, body, signature) in [
        (
            "GET",
            "/",
            &[][..],
            &empty,
            "tL+y4hxyHxgWVD30X3pWnGKHcPzmrIF+LThiAOhMxYU=",
        ),
        (
            "GET",
            "/testapi/v1/t1?p1=1&p2=2",
            &[],
            &empty,
            "hKDH1UlnQySSHjvIcZpDMbQHihTQ0XyVAKZaApabdeA=",
        ),
        (
            "POST",
            "/testapi/v1/t3",
            &[],
            &small,
            "hXm4iCxtpN22m4cbZb4lVLW5rhX8Ca82vCFqXzSTPe4=",
        ),
        ("POST", "/testapi/v1/t3", &[], &full, too_large),
        ("POST", "/testapi/v1/t3", &[], &large, too_large),
        (
            "POST",
            "/testapi/v1/t6",
            &[],
            &empty,
            "1gEDxeQGD5GovIkJJGcBaKnZ+VaPtrc4qBUHixjsPCQ=",
        ),
        (
            "GET",
            "/testapi/v1/t4",
            &[("X-Test1", "test-simple-header")],
            &empty,
            "8F9AybcRw+PLxnvT+H0JRkjROrrUgsxJTnRXMzqvcwY=",
        ),
        (
            "GET",
            "/testapi/v1/t4",
            &[("X-Test1", spaces)],
            &empty,
            "WtnneL539UadAAOJwnsXvPqT4Kt6z7HMgBEwAFpt3+c=",
        ),
        (
            "GET",
            "/testapi/v1/t4",
            &three,
            &empty,
            "Wus73Nx8jOYM+kkBFF2q8D1EATRIMr0WLWwpLBgkBqY=",
        ),
        (
            "GET",
            "/testapi/v1/t5",
            &extra,
            &empty,
            "Knd/jc0A5Ghhizjayr0AUUvl2MZjBpS3FDSzvtq4Ixc=",
        ),
        (
            "PUT",
            "/testapi/v1/t6",
            &[],
            &put,
            "GNBWEYSEWOLtu+7dD52da2C39aX/Jchpon3K/AmBqBU=",
        ),
    ] {
        let url = format!("https://{HOST}{path}");
        let value = header(
            Credentials::EdgeGrid(login()),
            request(method, &url, headers, body),
        );
        assert_eq!(
            value,
            format!(
                "EG1-HMAC-SHA256 client_token=akab-client-token-xxx-xxxxxxxxxxxxxxxx;\
                 access_token=akab-access-token-xxx-xxxxxxxxxxxxxxxx;\
                 timestamp=20140321T19:34:21+0000;nonce=nonce-xx-xxxx-xxxx-xxxx-xxxxxxxxxxxx;\
                 signature={signature}"
            ),
            "{method} {path}"
        );
    }
}

#[test]
fn the_checker_accepts_values_that_pirap_makes_up() {
    let made_up = EdgeGrid {
        nonce: String::new(),
        timestamp: String::new(),
        ..login()
    };
    let body = Memory::text("application/json", "{\"a\":1}");
    let headers = [("X-Test1", "a  b"), ("x-test3", "c")];
    let post = request("POST", "https://api.test/a?b=1", &headers, &body);
    let received = signed(Credentials::EdgeGrid(made_up), post, &body);
    let right = |received: &Received| CLIENT.check(received);
    refuses_another_path(&received, right);
    refuses_another_body(&received, right);
    let other = Client {
        client_secret: "other",
        ..CLIENT
    };
    assert!(other.check(&received).is_err());
    let value = received.header("authorization").unwrap();
    assert!(
        value.contains("timestamp=20150830T12:36:00+0000;"),
        "{value}"
    );
    assert!(
        value.contains("nonce=abababab-abab-4bab-abab-abababababab;"),
        "{value}"
    );
}

#[test]
fn a_base_url_stands_in_for_the_host_that_is_called() {
    let body = Memory::default();
    let through_a_proxy = EdgeGrid {
        base_url: format!("https://{HOST}/"),
        ..login()
    };
    let get = request("GET", "http://localhost:8080/", &[], &body);
    let value = header(Credentials::EdgeGrid(through_a_proxy), get);
    assert!(value.ends_with("signature=tL+y4hxyHxgWVD30X3pWnGKHcPzmrIF+LThiAOhMxYU="));
}

#[test]
fn a_base_url_without_a_scheme_is_an_https_host() {
    let body = Memory::default();
    for base_url in [HOST.to_owned(), format!(" {HOST}/ "), format!("{HOST}:443")] {
        let login = EdgeGrid {
            base_url: base_url.clone(),
            ..login()
        };
        let get = request("GET", "http://localhost:8080/", &[], &body);
        let value = header(Credentials::EdgeGrid(login), get);
        let wanted = "signature=tL+y4hxyHxgWVD30X3pWnGKHcPzmrIF+LThiAOhMxYU=";
        assert!(value.ends_with(wanted), "{base_url} {value}");
    }
}

#[test]
fn a_base_url_that_cannot_be_read_is_refused() {
    for base_url in [
        "https://",
        "ftp://a.test",
        "two words",
        "a.test:port",
        "/v1",
    ] {
        let login = EdgeGrid {
            base_url: base_url.to_owned(),
            ..login()
        };
        assert_eq!(
            refusal(Credentials::EdgeGrid(login)),
            "the base URL of EdgeGrid cannot be read",
            "{base_url}"
        );
    }
}
