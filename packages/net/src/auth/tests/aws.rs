use pirap_domain::request::{AwsSignature, Place};

use super::support::aws::check;
use super::*;

const SUITE_SECRET: &str = "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY";
const S3_SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const SESSION: &str = "AQoDYXdzEPT//////////wEXAMPLEtc764bNrC9SAPBSM22wDOk4x4HIZ8j4FZTwdQWLWsKWHGBuFqwAeMicRXmxfpSPfIeoIYRqTflfKD8YUuwthAx7mSEI/qkPpKPi/kMcGdQrmGdeehM4IC1NtBmUpp2wUE8phUZampKsburEDy0KPkyQDYwT7WZ0wq5VSXDvp75YU9HFvlRd8Tx6q6fE8YQcHNVXAkiY9q6d+xo0rKwT38xVqr7ZD0u0iPPkUL64lIZbqBAz+scqKmlzm8FDrypNC9Yjc8fPOLn9FX9KSYvKTr4rvx3iSIlTJabIQwj2ICCR/oLxBA==";

pub fn suite() -> AwsSignature {
    AwsSignature {
        access_key: "AKIDEXAMPLE".to_owned(),
        secret_key: secret(SUITE_SECRET),
        region: "us-east-1".to_owned(),
        service: "service".to_owned(),
        session_token: secret(""),
        place: Place::Header,
    }
}

fn s3() -> AwsSignature {
    AwsSignature {
        access_key: "AKIAIOSFODNN7EXAMPLE".to_owned(),
        secret_key: secret(S3_SECRET),
        service: "s3".to_owned(),
        ..suite()
    }
}

fn signature(login: AwsSignature, request: Unsigned<'_>) -> String {
    let value = header(Credentials::AwsSignature(login), request);
    value.split_once("Signature=").unwrap().1.to_owned()
}

#[test]
fn the_signature_matches_the_test_suite_of_aws() {
    let empty = Memory::default();
    let form = Memory::text(FORM, "Param1=value1");
    let vanilla = "5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31";
    let unreserved = "-._~0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let unreserved = format!("/?{unreserved}={unreserved}");
    for (name, method, path, headers, body, wanted) in [
        ("get-vanilla", "GET", "/", &[][..], &empty, vanilla),
        ("get-relative", "GET", "/example/..", &[], &empty, vanilla),
        (
            "get-relative-relative",
            "GET",
            "/example1/example2/../..",
            &[],
            &empty,
            vanilla,
        ),
        ("get-slash-dot-slash", "GET", "/./", &[], &empty, vanilla),
        ("get-slash", "GET", "//", &[], &empty, vanilla),
        (
            "get-slashes",
            "GET",
            "//example//",
            &[],
            &empty,
            "9a624bd73a37c9a373b5312afbebe7a714a789de108f0bdfe846570885f57e84",
        ),
        (
            "get-slash-pointless-dot",
            "GET",
            "/./example",
            &[],
            &empty,
            "ef75d96142cf21edca26f06005da7988e4f8dc83a165a80865db7089db637ec5",
        ),
        (
            "get-utf8",
            "GET",
            "/ሴ",
            &[],
            &empty,
            "8318018e0b0f223aa2bbf98705b62bb787dc9c0e678f255a891fd03141be5d85",
        ),
        (
            "get-space",
            "GET",
            "/example space/",
            &[],
            &empty,
            "652487583200325589f1fba4c7e578f72c47cb61beeca81406b39ddec1366741",
        ),
        (
            "get-vanilla-query-order-key-case",
            "GET",
            "/?Param2=value2&Param1=value1",
            &[],
            &empty,
            "b97d918cfa904a5beff61c982a1b6f458b799221646efd99d3219ec94cdf2500",
        ),
        (
            "get-vanilla-query-unreserved",
            "GET",
            &unreserved,
            &[],
            &empty,
            "9c3e54bfcdf0b19771a7f523ee5669cdf59bc7cc0884027167c21bb143a40197",
        ),
        (
            "get-vanilla-utf8-query",
            "GET",
            "/?ሴ=bar",
            &[],
            &empty,
            "2cdec8eed098649ff3a119c94853b13c643bcf08f8b0a1d91e12c9027818dd04",
        ),
        (
            "get-header-key-duplicate",
            "GET",
            "/",
            &[
                ("My-Header1", "value2"),
                ("My-Header1", "value2"),
                ("My-Header1", "value1"),
            ],
            &empty,
            "c9d5ea9f3f72853aea855b47ea873832890dbdd183b4468f858259531a5138ea",
        ),
        (
            "get-header-value-trim",
            "GET",
            "/",
            &[("My-Header1", " value1"), ("My-Header2", " \"a   b   c\"")],
            &empty,
            "acc3ed3afb60bb290fc8d2dd0098b9911fcaa05412b367055dee359757a9c736",
        ),
        (
            "post-vanilla",
            "POST",
            "/",
            &[],
            &empty,
            "5da7c1a2acd57cee7505fc6676e4e544621c30862966e37dddb68e92efbe5d6b",
        ),
        (
            "post-x-www-form-urlencoded",
            "POST",
            "/",
            &[("Content-Type", FORM)],
            &form,
            "ff11897932ad3f4e8b18135d722051e5ac45fc38421b1da7b9d196a0fe09473a",
        ),
    ] {
        let url = format!("https://example.amazonaws.com{path}");
        let request = request(method, &url, headers, body);
        assert_eq!(signature(suite(), request), wanted, "{name}");
    }
    let with_session = AwsSignature {
        session_token: secret(SESSION),
        ..suite()
    };
    let post = request("POST", "https://example.amazonaws.com/", &[], &empty);
    assert_eq!(
        signature(with_session, post),
        "85d96828115b5dc0cfc3bd16ad9e210dd772bbebba041836c64533a82be05ead"
    );
}

#[test]
fn the_signature_matches_the_examples_of_s3() {
    let empty = Memory::default();
    let welcome = Memory {
        bytes: b"Welcome to Amazon S3.".to_vec(),
        ..Memory::default()
    };
    let at = [("X-Amz-Date", "20130524T000000Z")];
    let range = [at[0], ("Range", "bytes=0-9")];
    let class = [
        at[0],
        ("Date", "Fri, 24 May 2013 00:00:00 GMT"),
        ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
    ];
    for (method, path, headers, body, wanted) in [
        (
            "GET",
            "/test.txt",
            &range[..],
            &empty,
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41",
        ),
        (
            "PUT",
            "/test%24file.text",
            &class,
            &welcome,
            "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd",
        ),
        (
            "PUT",
            "/test$file.text",
            &class,
            &welcome,
            "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd",
        ),
        (
            "GET",
            "/?lifecycle",
            &at,
            &empty,
            "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543",
        ),
        (
            "GET",
            "/?max-keys=2&prefix=J",
            &at,
            &empty,
            "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7",
        ),
    ] {
        let url = format!("https://examplebucket.s3.amazonaws.com{path}");
        let request = request(method, &url, headers, body);
        assert_eq!(signature(s3(), request), wanted, "{path}");
    }
}

#[test]
fn a_signed_url_matches_the_example_of_s3() {
    let body = Memory::default();
    let login = AwsSignature {
        place: Place::Query,
        ..s3()
    };
    let mut signer = Signer::new(Credentials::AwsSignature(login));
    let url = "https://examplebucket.s3.amazonaws.com/test.txt";
    let mut request = request("GET", url, &[], &body);
    let moment = Moment {
        unix_millis: 1_369_353_600_000,
        ..NOON
    };
    signer.sign(&mut request, &moment).unwrap();
    assert_eq!(
        request.target.query.as_deref(),
        Some(
            "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request&X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host&X-Amz-Signature=aeeed9bbccd4d02ee5c0109b86d86835f995330da4c265957d157751f604d404"
        )
    );
}

#[test]
fn the_checker_accepts_both_places_with_and_without_a_session() {
    let body = Memory::text("application/json; charset=utf-8", "{\"a\": 1}");
    let url = "https://api.test:8443/a%20b//c/../%E0%B8%AA?q=1+2&q=%2B&z&a=%7E";
    for service in ["execute-api", "s3"] {
        for place in [Place::Header, Place::Query] {
            for session in ["", SESSION] {
                let login = AwsSignature {
                    service: service.to_owned(),
                    session_token: secret(session),
                    place,
                    ..suite()
                };
                let typed = [("X-Amz-Target", "a  b"), ("Cookie", "s=1")];
                let post = request("POST", url, &typed, &body);
                let received = signed(Credentials::AwsSignature(login), post, &body);
                let right = |received: &Received| check(received, "AKIDEXAMPLE", SUITE_SECRET);
                refuses_another_path(&received, right);
                assert!(check(&received, "AKIDEXAMPLE", "other").is_err());
                if (service, place) != ("s3", Place::Query) {
                    refuses_another_body(&received, right);
                }
                let token = match place {
                    Place::Query => received.query_value("X-Amz-Security-Token"),
                    _ => received.header("x-amz-security-token").map(str::to_owned),
                };
                assert_eq!(token.unwrap_or_default(), session);
            }
        }
    }
}

#[test]
fn the_next_hop_is_signed_from_a_clean_request() {
    let body = Memory::default();
    for place in [Place::Header, Place::Query] {
        let login = AwsSignature {
            session_token: secret(SESSION),
            place,
            ..s3()
        };
        let mut signer = Signer::new(Credentials::AwsSignature(login));
        let mut request = request("GET", "https://a.test/one?x=1", &[], &body);
        signer.sign(&mut request, &NOON).unwrap();
        request.target.path = "/two".to_owned();
        request.target.host = "b.test".to_owned();
        let later = Moment {
            unix_millis: NOON.unix_millis + 5_000,
            ..NOON
        };
        signer.sign(&mut request, &later).unwrap();
        let received = on_the_wire(&request, &body);
        assert_eq!(check(&received, "AKIAIOSFODNN7EXAMPLE", S3_SECRET), Ok(()));
        let dates = received.all("x-amz-date").len();
        assert_eq!(dates, usize::from(place == Place::Header));
        assert_eq!(received.target.matches("X-Amz-Date=").count(), 1 - dates);
    }
}

#[test]
fn an_empty_service_is_read_from_the_host() {
    let body = Memory::default();
    for (host, service) in [
        ("examplebucket.s3.amazonaws.com", "s3"),
        ("b.s3.eu-west-1.amazonaws.com", "s3"),
        ("s3-us-west-2.amazonaws.com", "s3"),
        (
            "abc.execute-api.ap-southeast-1.amazonaws.com",
            "execute-api",
        ),
        ("search-x.us-east-1.es.amazonaws.com", "es"),
        ("email.us-east-1.amazonaws.com", "ses"),
        ("sts.amazonaws.com", "sts"),
        ("ec2.cn-north-1.amazonaws.com.cn", "ec2"),
    ] {
        let login = AwsSignature {
            service: String::new(),
            ..suite()
        };
        let request = request("GET", &format!("https://{host}/"), &[], &body);
        let value = header(Credentials::AwsSignature(login), request);
        let scope = format!("/us-east-1/{service}/aws4_request");
        assert!(value.contains(&scope), "{host} {value}");
    }
    let login = AwsSignature {
        service: String::new(),
        ..suite()
    };
    assert_eq!(
        refusal(Credentials::AwsSignature(login)),
        "AWS Signature needs the name of the service"
    );
}

#[test]
fn an_escape_that_is_not_utf_8_is_signed_as_it_is_sent() {
    let body = Memory::default();
    let wrong = "caf%EF%BF%BD";
    for (service, start, wanted) in [
        (
            "execute-api",
            "https://a.test/x?name=",
            "05ec8b0c56f5334b877384a423a3aa657a22021f875a97cea44f7a28b7bcd2ea",
        ),
        (
            "s3",
            "https://b.s3.amazonaws.com/",
            "d132b56ccba6c0a4a45799a0ab01bef35e2c4679973ceef7899fe92bdfd88a18",
        ),
    ] {
        let login = AwsSignature {
            service: service.to_owned(),
            ..suite()
        };
        let sign = |text: &str| {
            let get = request("GET", &format!("{start}{text}"), &[], &body);
            signed(Credentials::AwsSignature(login.clone()), get, &body)
        };
        let received = sign("caf%E9");
        let value = received.header("authorization").unwrap();
        assert!(value.ends_with(wanted), "{service} {value}");
        assert_eq!(check(&received, "AKIDEXAMPLE", SUITE_SECRET), Ok(()));
        let mut changed = sign(wrong);
        changed.target = changed.target.replace(wrong, "caf%E9");
        assert!(check(&changed, "AKIDEXAMPLE", SUITE_SECRET).is_err());
    }
}

#[test]
fn an_encoded_slash_in_a_key_of_s3_stays_encoded() {
    let body = Memory::default();
    let login = AwsSignature {
        service: "s3".to_owned(),
        ..suite()
    };
    let get = request("GET", "https://b.s3.amazonaws.com/a%2Fb", &[], &body);
    let received = signed(Credentials::AwsSignature(login), get, &body);
    let value = received.header("authorization").unwrap();
    let wanted = "a83503dde2738a866b71a59d87822aedaa25b37123afe31ed479315374dea248";
    assert!(value.ends_with(wanted), "{value}");
    assert_eq!(check(&received, "AKIDEXAMPLE", SUITE_SECRET), Ok(()));
}

#[test]
fn headers_that_http_2_removes_are_not_signed() {
    let body = Memory::default();
    let typed = [("Proxy-Connection", "keep-alive"), ("Upgrade", "h2c")];
    let get = request("GET", "https://api.test/", &typed, &body);
    let mut received = signed(Credentials::AwsSignature(suite()), get, &body);
    received.headers.retain(|(name, _)| {
        let removed = ["proxy-connection", "upgrade"];
        !removed.contains(&name.to_lowercase().as_str())
    });
    assert_eq!(check(&received, "AKIDEXAMPLE", SUITE_SECRET), Ok(()));
}

#[test]
fn the_time_that_a_url_already_gives_is_kept_once() {
    let body = Memory::default();
    let login = AwsSignature {
        place: Place::Query,
        ..suite()
    };
    let mut signer = Signer::new(Credentials::AwsSignature(login));
    let url = "https://api.test/a?X-Amz-Expires=60&x=1";
    let mut request = request("GET", url, &[], &body);
    for _ in 0..2 {
        signer.sign(&mut request, &NOON).unwrap();
        let received = on_the_wire(&request, &body);
        assert_eq!(received.target.matches("X-Amz-Expires").count(), 1);
        assert_eq!(received.query_value("X-Amz-Expires").as_deref(), Some("60"));
        assert_eq!(check(&received, "AKIDEXAMPLE", SUITE_SECRET), Ok(()));
    }
}
