use super::*;

const NOW: Timestamp = Timestamp::from_millis(1_700_000_000_000);

fn at(url: &str) -> Address {
    Address::of(url).unwrap()
}

fn later(millis: i64) -> Timestamp {
    Timestamp::from_millis(NOW.as_millis() + millis)
}

fn jar(taken: &[(&str, &str)]) -> Cookies {
    let mut jar = Cookies::default();
    for (index, (url, text)) in taken.iter().enumerate() {
        let now = later(i64::try_from(index).unwrap());
        jar.take(text, &at(url), now).unwrap();
    }
    jar
}

fn sent(jar: &Cookies, url: &str) -> String {
    let header = jar.header_for(&at(url), later(1000));
    header.map_or_else(String::new, |header| header.expose().to_owned())
}

fn refused(url: &str, text: &str) -> Option<CookieRefusal> {
    Cookies::default().take(text, &at(url), NOW).err()
}

#[test]
fn a_cookie_goes_back_to_its_host_and_to_no_other() {
    let jar = jar(&[
        ("https://shop.test/a", "host=1"),
        ("https://api.shop.test/a", "all=2; Domain=.Shop.TEST"),
    ]);
    assert_eq!(sent(&jar, "https://shop.test/a"), "host=1; all=2");
    assert_eq!(sent(&jar, "https://x.shop.test:99/a"), "all=2");
    assert_eq!(sent(&jar, "https://myshop.test/a"), "");
    assert_eq!(sent(&jar, "https://test/"), "");
}

#[test]
fn a_domain_in_another_script_is_the_same_in_every_spelling() {
    for domain in ["bücher.test", ".BÜCHER.test", "xn--bcher-kva.test"] {
        let text = format!("id=1; Domain={domain}");
        let jar = jar(&[("https://shop.bücher.test/", &text)]);
        assert_eq!(
            sent(&jar, "https://xn--bcher-kva.test/"),
            "id=1",
            "{domain}"
        );
    }
    let shared = Some(CookieRefusal::SharedDomain);
    for domain in ["公司.cn", "xn--55qx5d.cn"] {
        let text = format!("id=1; Domain={domain}");
        assert_eq!(refused("https://shop.公司.cn/", &text), shared, "{domain}");
    }
}

#[test]
fn a_domain_that_many_sites_share_is_refused() {
    let shared = Some(CookieRefusal::SharedDomain);
    assert_eq!(refused("https://shop.co.th", "a=1; Domain=co.th"), shared);
    assert_eq!(
        refused("https://a.github.io", "a=1; Domain=github.io"),
        shared
    );
    assert_eq!(refused("https://a.b.com", "a=1; Domain=com"), shared);
    assert_eq!(refused("https://a.example", "a=1; Domain=example"), shared);
    let other = Some(CookieRefusal::OtherDomain);
    assert_eq!(refused("https://a.test", "a=1; Domain=b.test"), other);
    assert_eq!(refused("https://a.test", "a=1; Domain=x.a.test"), other);
    assert_eq!(
        refused("http://10.0.0.1", "a=1; Domain=0.0.1"),
        Some(CookieRefusal::SharedDomain)
    );
    let jar = jar(&[
        ("http://localhost", "a=1; Domain=localhost"),
        ("http://10.0.0.1", "b=1; Domain=10.0.0.1"),
        ("https://github.io", "c=1; Domain=github.io"),
    ]);
    assert_eq!(sent(&jar, "http://localhost:81/"), "a=1");
    assert_eq!(sent(&jar, "http://x.localhost/"), "");
    assert_eq!(sent(&jar, "http://10.0.0.1/"), "b=1");
    assert_eq!(sent(&jar, "https://github.io/"), "c=1");
    assert_eq!(sent(&jar, "https://a.github.io/"), "");
}

#[test]
fn a_path_covers_whole_steps_and_the_longest_goes_first() {
    let jar = jar(&[
        ("http://a.test/x/y/z", "usual=1"),
        ("http://a.test/", "top=2"),
        ("http://a.test/", "deep=3; Path=/x/y/z"),
        ("http://a.test/x", "wrong=4; Path=x"),
        ("http://a.test/", "slash=5; Path=/x/"),
    ]);
    assert_eq!(
        sent(&jar, "http://a.test/x/y/z?q=/"),
        "deep=3; usual=1; slash=5; top=2; wrong=4"
    );
    assert_eq!(sent(&jar, "http://a.test/x/yy"), "slash=5; top=2; wrong=4");
    assert_eq!(sent(&jar, "http://a.test/x"), "top=2; wrong=4");
}

#[test]
fn a_cookie_ends_when_the_server_says_so_and_stays_when_it_says_nothing() {
    let url = "http://a.test/";
    let mut jar = jar(&[
        (url, "stays=1"),
        (
            url,
            "age=2; Max-Age=60; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        ),
        (url, "date=3; Expires=Tue, 14 Nov 2023 22:14:20 GMT"),
        (url, "far=4; Max-Age=99999999999999999999"),
        (url, "bad=5; Max-Age=1x; Expires=never"),
    ]);
    let names =
        |jar: &Cookies| -> Vec<String> { jar.iter().map(|cookie| cookie.name.clone()).collect() };
    assert_eq!(names(&jar), ["stays", "age", "date", "far", "bad"]);
    let ends = |jar: &Cookies, name: &str| {
        jar.iter()
            .find(|cookie| cookie.name == name)
            .unwrap()
            .expires
    };
    assert_eq!(ends(&jar, "stays"), None);
    assert_eq!(ends(&jar, "bad"), None);
    assert_eq!(ends(&jar, "far"), Some(later(3 + 400 * 24 * 3_600_000)));
    let mut distant = Cookies::default();
    let text = "a=1; Expires=Thu, 01 Jan 2099 00:00:00 GMT";
    distant.take(text, &at(url), NOW).unwrap();
    let most = later(400 * 24 * 3_600_000);
    assert_eq!(ends(&distant, "a"), Some(most));
    let in_a_year = later(365 * 24 * 3_600_000);
    let header = jar.header_for(&at(url), in_a_year).unwrap();
    assert_eq!(header.expose(), "stays=1; far=4; bad=5");
    for end in [
        "Max-Age=0",
        "Max-Age=-1",
        "Expires=Thu, 01 Jan 1970 00:00:00 GMT",
    ] {
        jar.take("stays=x", &at(url), NOW).unwrap();
        jar.take(&format!("stays=; {end}"), &at(url), NOW).unwrap();
        assert!(!names(&jar).contains(&"stays".to_owned()), "{end}");
    }
    jar.forget_expired(in_a_year);
    assert_eq!(names(&jar), ["far", "bad"]);
}

#[test]
fn a_secure_cookie_needs_https_except_on_this_computer() {
    let needs_tls = Some(CookieRefusal::NeedsTls);
    assert_eq!(refused("http://a.test", "a=1; Secure"), needs_tls);
    let mut jar = jar(&[
        ("https://a.test", "a=1; secure"),
        ("http://localhost:3000", "b=2; Secure"),
        ("https://127.0.0.1", "c=3; Secure"),
    ]);
    assert_eq!(sent(&jar, "https://a.test"), "a=1");
    assert_eq!(sent(&jar, "http://a.test"), "");
    assert_eq!(sent(&jar, "http://localhost:3000"), "b=2");
    assert_eq!(sent(&jar, "http://127.0.0.1"), "c=3");
    let take = |jar: &mut Cookies, url: &str, text: &str| jar.take(text, &at(url), NOW);
    let covers = Err(CookieRefusal::CoversASecureOne);
    assert_eq!(take(&mut jar, "http://a.test/x", "a=0"), covers);
    assert_eq!(
        take(&mut jar, "http://x.a.test/", "a=0; Domain=a.test"),
        covers
    );
    assert_eq!(take(&mut jar, "http://a.test", "b=0"), Ok(()));
    assert_eq!(sent(&jar, "https://a.test"), "a=1; b=0");
}

#[test]
fn a_name_that_promises_something_must_keep_it() {
    let broken = Some(CookieRefusal::BrokenPromise);
    let url = "https://a.test/";
    for text in [
        "__Secure-a=1",
        "__secure-a=1",
        "__Host-a=1; Secure",
        "__Host-a=1; Path=/",
        "__Host-a=1; Secure; Path=/x",
        "__HOST-a=1; Secure; Path=/; Domain=a.test",
        "=__Host-a=1; Secure; Path=/",
        "__Secure-a",
    ] {
        assert_eq!(refused(url, text), broken, "{text}");
    }
    for text in ["__Secure-a=1; Secure", "__Host-a=1; Secure; Path=/"] {
        assert_eq!(refused(url, text), None, "{text}");
        assert_eq!(refused("http://localhost", text), None, "{text}");
    }
}

#[test]
fn a_name_and_a_value_are_read_as_browsers_do() {
    let url = "http://a.test/";
    for (text, expected) in [
        (" a = b c ; Path=/", "a=b c"),
        ("a=\"b\"", "a=\"b\""),
        ("a=b=c", "a=b=c"),
        ("alone", "alone"),
        ("=alone", "alone"),
        ("a=", "a="),
        ("ก=ข", "ก=ข"),
    ] {
        assert_eq!(sent(&jar(&[(url, text)]), url), expected, "{text}");
    }
    assert_eq!(refused(url, "; Path=/"), Some(CookieRefusal::Empty));
    assert_eq!(refused(url, "a=b\nc"), Some(CookieRefusal::Character));
    let long = format!("a={}", "b".repeat(Cookies::MOST_BYTES));
    assert_eq!(refused(url, &long), Some(CookieRefusal::TooLong));
    assert_eq!(refused(url, &long[..Cookies::MOST_BYTES + 1]), None);
}

#[test]
fn a_new_value_takes_the_place_of_the_old_one() {
    let url = "http://a.test/";
    let jar = jar(&[
        (url, "a=1"),
        (url, "b=2"),
        (url, "a=3; HttpOnly; SameSite=lax"),
        (url, "a=4; Domain=a.test"),
    ]);
    assert_eq!(sent(&jar, url), "a=3; b=2; a=4");
    let first = jar.iter().next().unwrap();
    assert_eq!(first.created_at, NOW);
    assert!(first.is_http_only);
    assert_eq!(first.same_site, Some(SameSite::Lax));
    let first = first.clone();
    let mut jar = jar;
    jar.remove(&first);
    assert_eq!(sent(&jar, url), "b=2; a=4");
}

#[test]
fn a_cookie_from_a_form_follows_the_same_rules() {
    let mut jar = jar(&[
        ("http://a.test/", "a=1; HttpOnly"),
        ("http://a.test/", "b=2"),
    ]);
    let old = jar.iter().next().unwrap().clone();
    let with = |change: &dyn Fn(&mut Cookie)| {
        let mut cookie = old.clone();
        change(&mut cookie);
        cookie
    };
    jar.put(with(&|cookie| cookie.value = SecretValue::new("3")))
        .unwrap();
    assert_eq!(sent(&jar, "http://a.test/"), "a=3; b=2");
    let before = jar.clone();
    let mut refused = |change: &dyn Fn(&mut Cookie)| jar.put(with(change)).unwrap_err();
    let shared = refused(&|cookie| {
        cookie.domain = "co.th".to_owned();
        cookie.is_for_subdomains = true;
    });
    assert_eq!(shared, CookieRefusal::SharedDomain);
    let broken = refused(&|cookie| cookie.name = "__Secure-a".to_owned());
    assert_eq!(broken, CookieRefusal::BrokenPromise);
    for (name, value) in [("a;b", "1"), ("a=b", "1"), ("a", "1;2"), ("a", "1\r\nX: 2")] {
        let refused = refused(&|cookie| {
            cookie.name = name.to_owned();
            cookie.value = SecretValue::new(value);
        });
        assert_eq!(refused, CookieRefusal::Character, "{name}={value}");
    }
    assert_eq!(jar, before);
}

#[test]
fn the_oldest_cookies_make_room() {
    let mut jar = jar(&[("https://a.test/", "secure=1; Secure")]);
    for number in 0..Cookies::MOST_FOR_A_DOMAIN {
        let now = later(i64::try_from(number).unwrap());
        jar.take(&format!("n{number}=1"), &at("https://a.test/"), now)
            .unwrap();
    }
    let names: Vec<&str> = jar.iter().map(|cookie| cookie.name.as_str()).collect();
    assert_eq!(names.len(), Cookies::MOST_FOR_A_DOMAIN);
    assert_eq!(names[..2], ["secure", "n1"]);
    for number in 0..Cookies::MOST {
        jar.take("a=1", &at(&format!("https://h{number}.test/")), later(1000))
            .unwrap();
    }
    assert_eq!(jar.iter().count(), Cookies::MOST);
}

#[test]
fn a_cookie_does_not_print_its_value() {
    let jar = jar(&[("http://a.test/", "session=hunter2")]);
    assert!(!format!("{jar:?}").contains("hunter2"));
}

fn orders() -> DocPath {
    "collections/orders/collection.yaml".parse().unwrap()
}

fn jar_with_a_private_cookie(text: &str) -> Cookies {
    let mut jar = jar(&[("https://shop.test/", "host=1")]);
    let from = at("https://shop.test/");
    jar.take_private(text, &from, NOW, &orders()).unwrap();
    jar
}

#[test]
fn a_private_cookie_of_a_script_names_its_collection_on_every_path_until_it_ends() {
    let jar = jar_with_a_private_cookie("copy=2; Path=/deep; Domain=shop.test; Max-Age=5");
    let private = |url: &str, now| jar.scripts_with_something_private_for(&at(url), now);
    assert_eq!(private("https://shop.test/", NOW), [orders()].into());
    assert_eq!(private("https://api.shop.test/", NOW), [orders()].into());
    assert_eq!(private("https://bank.test/", NOW), [].into());
    assert_eq!(private("https://shop.test/", later(5_000)), [].into());
}

#[test]
fn a_private_cookie_is_left_out_unless_its_collection_is_agreed_or_the_server_sets_it_again() {
    let mut jar = jar_with_a_private_cookie("copy=2");
    let sent_with = |agreed: &BTreeSet<DocPath>, jar: &Cookies| {
        let mut jar = jar.clone();
        jar.leave_private_ones_except_of(agreed);
        sent(&jar, "https://shop.test/")
    };
    assert_eq!(sent_with(&[].into(), &jar), "host=1");
    assert_eq!(sent_with(&[orders()].into(), &jar), "host=1; copy=2");
    jar.take("copy=3", &at("https://shop.test/"), NOW).unwrap();
    assert_eq!(sent_with(&[].into(), &jar), "host=1; copy=3");
}
