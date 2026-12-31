use pirap_domain::request::Place;

use super::support::{basic, text};
use super::*;

fn token(place: Place, name: &str, value: &str) -> Credentials {
    Credentials::Text {
        place,
        name: name.to_owned(),
        value: secret(value),
    }
}

fn basic_login(username: &str, password: &str) -> Credentials {
    Credentials::Basic {
        username: username.to_owned(),
        password: secret(password),
    }
}

#[test]
fn basic_matches_rfc_7617() {
    let body = Memory::default();
    let get = || request("GET", "http://api.test/", &[], &body);
    assert_eq!(
        header(basic_login("Aladdin", "open sesame"), get()),
        "Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ=="
    );
    assert_eq!(
        header(basic_login("test", "123£"), get()),
        "Basic dGVzdDoxMjPCow=="
    );
    let received = signed(basic_login("me", "a:b"), get(), &body);
    assert_eq!(basic::check(&received, "me", "a:b"), Ok(()));
    assert!(basic::check(&received, "me", "a:c").is_err());
}

#[test]
fn a_token_goes_to_the_header_the_query_or_a_cookie() {
    let body = Memory::default();
    let url = "http://api.test/a?x=1";
    let get = || request("GET", url, &[("cookie", "session=9")], &body);

    let received = signed(
        token(Place::Header, "Authorization", "Bearer t"),
        get(),
        &body,
    );
    assert_eq!(
        text::check_header(&received, "authorization", "Bearer t"),
        Ok(())
    );
    assert!(text::check_header(&received, "authorization", "Bearer u").is_err());

    let received = signed(token(Place::Query, "api key", "a+b&c=ส้ม"), get(), &body);
    assert_eq!(text::check_query(&received, "api key", "a+b&c=ส้ม"), Ok(()));
    assert_eq!(text::check_query(&received, "x", "1"), Ok(()));
    assert!(received.target.is_ascii());

    let received = signed(token(Place::Cookie, "key", "v"), get(), &body);
    assert_eq!(text::check_cookie(&received, "key", "v"), Ok(()));
    assert_eq!(text::check_cookie(&received, "session", "9"), Ok(()));
    assert_eq!(received.all("cookie").len(), 1);
}

#[test]
fn signing_the_next_hop_replaces_what_was_added() {
    let body = Memory::default();
    for place in [Place::Header, Place::Query, Place::Cookie] {
        for headers in [&[][..], &[("Cookie", "session=9")]] {
            let mut request = request("GET", "http://api.test/a?x=1", headers, &body);
            let mut signer = Signer::new(token(place, "key", "v"));
            signer.sign(&mut request, &NOON).unwrap();
            let once = on_the_wire(&request, &body);
            signer.sign(&mut request, &NOON).unwrap();
            let twice = on_the_wire(&request, &body);
            assert_eq!(once.target, twice.target);
            assert_eq!(once.headers, twice.headers);
        }
    }
    let mut request = request("GET", "http://api.test/a", &[], &body);
    let mut signer = Signer::new(token(Place::Query, "key", "v"));
    signer.sign(&mut request, &NOON).unwrap();
    request.target = target("http://api.test/b?key=v&next=2");
    signer.sign(&mut request, &NOON).unwrap();
    assert_eq!(request.target.query.as_deref(), Some("next=2&key=v"));
}

#[test]
fn a_header_that_the_user_wrote_stays() {
    let body = Memory::default();
    let mine = [("authorization", "Mine")];
    let mut request = request("GET", "http://api.test/a", &mine, &body);
    let mut signer = Signer::new(basic_login("me", "pw"));
    signer.sign(&mut request, &NOON).unwrap();
    signer.sign(&mut request, &NOON).unwrap();
    assert_eq!(request.headers, owned(&mine));

    let aws = Credentials::AwsSignature(super::aws::suite());
    let mut signer = Signer::new(aws);
    signer.sign(&mut request, &NOON).unwrap();
    assert_eq!(request.headers, owned(&mine));

    let mut signer = Signer::new(Credentials::Digest(super::digest::login("me", "pw")));
    signer.sign(&mut request, &NOON).unwrap();
    let asked = ("WWW-Authenticate", "Digest realm=\"r\", nonce=\"n\"");
    assert_eq!(signer.answer(401, &owned(&[asked])), Ok(Next::Done));
}

#[test]
fn a_value_of_two_lines_is_refused_without_showing_it() {
    for place in [Place::Header, Place::Cookie] {
        let reason = refusal(token(place, "X-Key", "hunter2\r\nX-Evil: 1"));
        assert_eq!(reason, "the value for X-Key is more than one line");
    }
    assert_eq!(
        refusal(token(Place::Query, "", "hunter2")),
        "the key has no name"
    );
}

#[test]
fn a_key_replaces_a_header_of_pirap_and_yields_to_one_that_the_user_typed() {
    let body = Memory::default();
    for name in ["user-agent", "Accept"] {
        let of_pirap = [("User-Agent", "Pirap/1"), ("Accept", "*/*")];
        let mut request = request("GET", "http://api.test/", &of_pirap, &body);
        request.typed.clear();
        let mut signer = Signer::new(token(Place::Header, name, "mykey"));
        for _ in 0..2 {
            signer.sign(&mut request, &NOON).unwrap();
            let received = on_the_wire(&request, &body);
            assert_eq!(text::check_header(&received, name, "mykey"), Ok(()));
            assert_eq!(request.headers.len(), 2);
        }
        signer.added.take_back(&mut request);
        assert_eq!(request.headers, owned(&of_pirap));

        request.typed.push(name.to_uppercase());
        signer.sign(&mut request, &NOON).unwrap();
        assert_eq!(request.headers, owned(&of_pirap));
    }
}

#[test]
fn a_key_named_cookie_joins_the_cookies_of_the_jar() {
    let body = Memory::default();
    for (jar, wanted) in [
        (
            &[("Cookie", "session=9; b=1")][..],
            "session=9; b=1; key=v; b=1",
        ),
        (&[], "key=v; b=1"),
    ] {
        let mut request = request("GET", "http://api.test/", jar, &body);
        request.typed.clear();
        let mut signer = Signer::new(token(Place::Header, "cookie", "key=v; b=1"));
        for _ in 0..2 {
            signer.sign(&mut request, &NOON).unwrap();
            assert_eq!(request.headers, owned(&[("Cookie", wanted)]));
        }
        signer.added.take_back(&mut request);
        assert_eq!(request.headers, owned(jar));
    }
    let typed = [("Cookie", "mine=1")];
    let mut request = request("GET", "http://api.test/", &typed, &body);
    let mut signer = Signer::new(token(Place::Header, "Cookie", "key=v"));
    signer.sign(&mut request, &NOON).unwrap();
    assert_eq!(request.headers, owned(&typed));
}
