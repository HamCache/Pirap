#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use common::Opened;
use common::shop::Shop;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Bounds, Modifiers, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px, size,
};
use pirap_application::ports::DocumentStore as _;
use pirap_domain::{Cookie, Cookies, LanguageCode, SameSite, SecretValue, Timestamp};
use pirap_ui::dev::states::STATES;
use pirap_ui::shared::{Command, Menu};
use pirap_ui::window::{FULL, SMALLEST};

const DOMAINS: usize = 20;
const MANY: usize = 150;
const LANGUAGES: [&str; 2] = ["en", "th"];
const DOTS: &str = "••••••••";
const FAR: i64 = 4_000_000_000_000;

const FIRST: usize = 0;
const SECOND: usize = 1;

fn cookie(domain: &str, name: &str, value: &str, order: i64) -> Cookie {
    Cookie {
        name: name.to_owned(),
        value: SecretValue::new(value),
        domain: domain.to_owned(),
        is_for_subdomains: false,
        path: "/".to_owned(),
        expires: Some(Timestamp::from_millis(FAR)),
        is_secure: false,
        is_http_only: false,
        same_site: None,
        created_at: Timestamp::from_millis(order),
        private_to_scripts_of: None,
    }
}

fn shop_with_cookies() -> Shop {
    let shop = Shop::usual();
    let cookies = [
        Cookie {
            is_http_only: true,
            same_site: Some(SameSite::Strict),
            ..cookie("shop.test", "session_id", "made-up-session", 1)
        },
        cookie("shop.test", "theme", "blue-mode", 2),
        cookie("auth.test", "refresh", "made-up-refresh", 3),
    ];
    put(&shop, &cookies);
    shop
}

fn put(shop: &Shop, cookies: &[Cookie]) {
    let put = |jar: &mut Cookies| {
        for cookie in cookies {
            jar.put(cookie.clone()).unwrap();
        }
    };
    shop.workspace.documents.change_cookies(&put).unwrap();
}

fn shop_with_many_cookies() -> Shop {
    let shop = Shop::usual();
    let cookies: Vec<Cookie> = (0..DOMAINS * MANY)
        .map(|index| {
            let (domain, order) = (format!("d{}.test", index / MANY), index as i64);
            cookie(&domain, &format!("c{index}"), "made-up", order)
        })
        .collect();
    put(&shop, &cookies);
    shop
}

fn kept(shop: &Shop) -> Vec<String> {
    let cookies = shop.workspace.documents.load_cookies().unwrap();
    let mut kept: Vec<String> = cookies
        .iter()
        .map(|cookie| {
            format!(
                "{} {}={}",
                cookie.domain,
                cookie.name,
                cookie.value.expose()
            )
        })
        .collect();
    kept.sort();
    kept
}

const ALL: [&str; 3] = [
    "auth.test refresh=made-up-refresh",
    "shop.test session_id=made-up-session",
    "shop.test theme=blue-mode",
];

fn opened<'a>(shop: &Shop, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut app = shop.open(Menu::Request, cx);
    app.click("cookies");
    app
}

fn write_in(app: &mut Opened<'_>, field: &'static str, text: &str) {
    app.click(field);
    app.replace(text);
}

fn tab_to(app: &mut Opened<'_>, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    for _ in 0..80 {
        if app.is_focused(id.clone()) {
            return;
        }
        app.press("tab");
    }
    panic!("Tab does not reach {id:?}");
}

fn resize(app: &mut Opened<'_>, (width, height): (f32, f32)) {
    let window = app.cx.update(|window, _| window.window_handle());
    app.cx
        .simulate_window_resize(window, size(px(width), px(height)));
    app.settle();
}

fn fits(app: &mut Opened<'_>, id: &'static str, (width, height): (f32, f32)) {
    let place = app.find(id).bounds();
    let right = f32::from(place.origin.x + place.size.width);
    let bottom = f32::from(place.origin.y + place.size.height);
    assert!(
        right <= width && bottom <= height && f32::from(place.origin.x) >= 0.,
        "{id} is outside a {width}x{height} window: {place:?}"
    );
}

#[gpui_kit::test]
fn the_window_lists_the_cookies_by_domain_with_the_values_hidden(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    for text in ["shop.test", "auth.test", "session_id", "theme", "refresh"] {
        assert!(app.says(text), "{text}: {:?}", app.texts());
    }
    assert!(app.says("HttpOnly"));
    for value in ["made-up-session", "blue-mode", "made-up-refresh"] {
        assert!(!app.says(value), "{value} is shown");
        let labels = app.labels();
        let shown: Vec<_> = labels
            .iter()
            .filter(|label| label.contains(value))
            .collect();
        assert!(shown.is_empty(), "{value}: {shown:?}");
    }
    assert_eq!(app.label(("cookie-value", FIRST)), DOTS);
    assert!(app.is_focused("cookie-add"));

    app.click(("cookie-eye", SECOND));
    assert_eq!(app.label(("cookie-value", SECOND)), "blue-mode");
    assert_eq!(app.label(("cookie-value", FIRST)), DOTS);
    app.click(("cookie-eye", SECOND));
    assert_eq!(app.label(("cookie-value", SECOND)), DOTS);

    app.click(("cookie-eye", FIRST));
    app.click("cookies-close");
    app.click("cookies");
    assert_eq!(app.label(("cookie-value", FIRST)), DOTS);
}

#[gpui_kit::test]
fn the_search_keeps_the_domains_and_names_that_match(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    write_in(&mut app, "cookies-search", "AUTH");
    assert!(app.says("refresh"));
    assert!(!app.says("theme"));
    write_in(&mut app, "cookies-search", "them");
    assert!(app.says("theme"));
    assert!(!app.says("session_id"));
    write_in(&mut app, "cookies-search", "nothing");
    assert!(app.says("No cookie matches"), "{:?}", app.texts());
}

#[gpui_kit::test]
fn a_cookie_is_added_from_the_form(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click("cookie-add");
    assert!(app.is_focused("cookie-name-field"));
    app.write("sid");
    write_in(&mut app, "cookie-value-field", "made-up-new");
    assert!(!app.says("made-up-new"), "the value is typed in the clear");
    write_in(&mut app, "cookie-domain-field", "new.test");
    app.click("cookie-secure");
    app.click("cookie-subdomains");
    app.click("cookie-save");

    assert!(!app.has("cookie-save"));
    assert!(app.is_focused("cookie-add"));
    assert!(kept(&shop).contains(&"new.test sid=made-up-new".to_owned()));
    let cookies = shop.workspace.documents.load_cookies().unwrap();
    let new = cookies.iter().find(|cookie| cookie.name == "sid").unwrap();
    assert!(new.is_secure && new.is_for_subdomains && !new.is_http_only);
    assert_eq!((new.path.as_str(), new.expires), ("/", None));
}

#[gpui_kit::test]
fn cancel_leaves_the_cookies_as_they_were(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click(("cookie-add-here", FIRST));
    app.write("sid");
    app.click("cookie-cancel");

    assert!(app.has("cookie-add"));
    assert_eq!(kept(&shop), ALL);
}

#[gpui_kit::test]
fn add_to_this_domain_starts_the_form_with_the_domain(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click(("cookie-add-here", SECOND));
    app.write("sid");
    app.click("cookie-save");

    assert!(kept(&shop).contains(&"auth.test sid=".to_owned()));
}

#[gpui_kit::test]
fn a_changed_cookie_keeps_http_only_same_site_and_its_time(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click(("cookie-edit", FIRST));
    assert!(app.says("HttpOnly and SameSite stay as the server set them"));
    write_in(&mut app, "cookie-value-field", "made-up-changed");
    app.press("enter");

    assert!(kept(&shop).contains(&"shop.test session_id=made-up-changed".to_owned()));
    let cookies = shop.workspace.documents.load_cookies().unwrap();
    let changed = cookies
        .iter()
        .find(|cookie| cookie.name == "session_id")
        .unwrap();
    assert!(changed.is_http_only);
    assert_eq!(changed.same_site, Some(SameSite::Strict));
    assert_eq!(
        changed.expires,
        Some(Timestamp::from_millis(FAR - FAR % 1000))
    );
}

#[gpui_kit::test]
fn one_a_domain_or_all_are_deleted_and_one_undo_puts_them_back(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click(("cookie-delete", SECOND));
    assert_eq!(kept(&shop), ALL[..2]);
    assert_eq!(
        app.label("cookie-deleted"),
        "Deleted 1 cookie from shop.test"
    );
    assert!(app.is_focused("cookie-add"));
    app.click(("cookie-undo", FIRST));
    assert_eq!(kept(&shop), ALL);
    assert!(!app.has("cookie-deleted"));

    app.click(("cookie-delete-domain", FIRST));
    assert_eq!(kept(&shop), ALL[..1]);
    assert_eq!(
        app.label("cookie-deleted"),
        "Deleted 2 cookies from shop.test"
    );

    app.click("cookies-delete-all");
    assert_eq!(kept(&shop), Vec::<String>::new());
    assert!(app.says("No cookies yet"));
    assert_eq!(app.label("cookie-deleted"), "Deleted 1 cookie");
    app.click(("cookie-undo", FIRST));
    assert_eq!(kept(&shop), ALL[..1]);

    app.click("cookies-delete-all");
    app.click("cookies-close");
    app.click("cookies");
    assert!(!app.has("cookie-deleted"), "the undo outlived the window");
    assert!(app.says("No cookies yet"));
    assert!(app.is_focused("cookie-add"));
}

#[gpui_kit::test]
fn a_domain_that_many_sites_share_is_refused_in_both_languages(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);
    let said = [
        "Many sites share co.th. Enter a full name, such as shop.co.th",
        "co.th เป็นส่วนท้ายที่หลายเว็บใช้ร่วมกัน ใส่ชื่อเต็ม เช่น shop.co.th",
    ];

    for (language, said) in LANGUAGES.into_iter().zip(said) {
        app.click("cookies-close");
        app.send(Command::SwitchLanguage(
            LanguageCode::parse(language).unwrap(),
        ));
        app.click("cookies");
        app.click("cookie-add");
        app.write("sid");
        write_in(&mut app, "cookie-domain-field", "co.th");
        app.click("cookie-save");

        assert_eq!(app.label("cookie-alert"), said);
        assert_eq!(kept(&shop), ALL);
        app.click("cookie-domain-field");
        app.write("x");
        assert!(!app.has("cookie-alert"), "the trouble stays after typing");
        app.click("cookie-cancel");
    }
}

#[gpui_kit::test]
fn a_time_that_cannot_be_read_or_has_passed_is_refused(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click(("cookie-add-here", FIRST));
    app.write("sid");
    write_in(&mut app, "cookie-expires-field", "tomorrow");
    app.click("cookie-save");
    assert_eq!(
        app.label("cookie-alert"),
        "Enter a time such as 2027-01-31 18:00"
    );
    write_in(&mut app, "cookie-expires-field", "1999-01-01 00:00");
    app.click("cookie-save");
    assert_eq!(app.label("cookie-alert"), "This time has passed");
    assert_eq!(kept(&shop), ALL);
}

#[gpui_kit::test]
fn only_the_buttons_close_the_window_and_the_focus_goes_back(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    for _ in 0..2 {
        app.press("escape");
        app.cx
            .simulate_click(point(px(4.), px(4.)), Modifiers::default());
        app.settle();
        assert!(app.has("modal-panel"), "the window closed by itself");
        if app.has("cookie-add") {
            app.click("cookie-add");
        }
    }
    assert!(app.has("cookie-save"));
    assert!(
        !app.has("cookies-close"),
        "the form has Cancel and Save only"
    );
    app.click("cookie-cancel");
    app.click("cookies-close");

    assert!(!app.has("modal-panel"));
    assert!(app.is_focused("cookies"));
}

#[gpui_kit::test]
fn every_button_works_with_the_keyboard(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = shop.open(Menu::Request, cx);
    let push = |app: &mut Opened<'_>, id: gpui_kit::ElementId| {
        tab_to(app, id);
        app.press("enter");
    };

    push(&mut app, "cookies".into());
    push(&mut app, ("cookie-eye", SECOND).into());
    assert_eq!(app.label(("cookie-value", SECOND)), "blue-mode");
    push(&mut app, ("cookie-delete", SECOND).into());
    assert_eq!(kept(&shop), ALL[..2]);
    push(&mut app, ("cookie-undo", FIRST).into());
    assert_eq!(kept(&shop), ALL);
    push(&mut app, ("cookie-delete-domain", SECOND).into());
    assert_eq!(kept(&shop), ALL[1..]);
    push(&mut app, ("cookie-add-here", FIRST).into());
    push(&mut app, "cookie-cancel".into());
    push(&mut app, ("cookie-edit", FIRST).into());
    push(&mut app, "cookie-value-eye".into());
    assert_eq!(app.find("cookie-value-eye").focused(), Some(true));
    push(&mut app, "cookie-save".into());
    push(&mut app, "cookie-add".into());
    app.write("sid");
    tab_to(&mut app, "cookie-secure");
    app.press("space");
    tab_to(&mut app, "cookie-subdomains");
    app.press("space");
    tab_to(&mut app, "cookie-domain-field");
    app.write("new.test");
    push(&mut app, "cookie-save".into());
    assert!(kept(&shop).contains(&"new.test sid=".to_owned()));
    push(&mut app, "cookies-delete-all".into());
    assert_eq!(kept(&shop), Vec::<String>::new());
    push(&mut app, "cookies-close".into());
    assert!(!app.has("modal-panel"));
    assert!(app.is_focused("cookies"));
}

#[gpui_kit::test]
fn the_window_fits_the_usual_and_the_smallest_window(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = shop.open(Menu::Request, cx);
    let states: Vec<&str> = STATES
        .iter()
        .copied()
        .filter(|state| state.starts_with("cookie-"))
        .collect();
    assert_eq!(states.len(), 6);

    for size in [FULL, SMALLEST] {
        resize(&mut app, size);
        for state in &states {
            app.show(state);
            fits(&mut app, "modal-panel", size);
            let last = if app.has("cookie-save") {
                "cookie-save"
            } else {
                "cookies-close"
            };
            fits(&mut app, last, size);
            if app.has("cookie-save") {
                app.click("cookie-cancel");
            }
            app.click("cookies-close");
        }
    }
}

#[gpui_kit::test]
fn the_link_beside_the_cookie_header_opens_the_window(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = shop.open(Menu::Request, cx);
    app.show("req-headers-added");

    tab_to(&mut app, "open-cookies");
    app.press("enter");

    assert!(app.has("modal-panel"));
    app.click("cookies-close");
    assert!(app.is_focused("cookies"));
}

fn second_click(app: &mut Opened<'_>, position: Point<Pixels>) {
    app.cx.simulate_event(MouseDownEvent {
        position,
        click_count: 2,
        ..MouseDownEvent::default()
    });
    app.cx.simulate_event(MouseUpEvent {
        position,
        click_count: 2,
        ..MouseUpEvent::default()
    });
    app.settle();
}

fn click_before_the_answers(app: &mut Opened<'_>, id: &'static str) {
    app.cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
}

fn write_before_the_answers(app: &mut Opened<'_>, text: &str) {
    app.cx.update(|window, cx| {
        window.render_frame(cx);
        window.input(text, cx);
    });
}

fn typed_in(app: &mut Opened<'_>, field: &'static str) -> String {
    app.find(field).value().unwrap_or_default().to_owned()
}

fn named(shop: &Shop, name: &str) -> Cookie {
    let cookies = shop.workspace.documents.load_cookies().unwrap();
    let found = cookies.iter().find(|cookie| cookie.name == name);
    found.unwrap().clone()
}

fn open_in(app: &mut Opened<'_>, language: &str) {
    app.click("cookies-close");
    app.send(Command::SwitchLanguage(
        LanguageCode::parse(language).unwrap(),
    ));
    app.click("cookies");
}

#[gpui_kit::test]
fn a_double_click_deletes_one_thing_and_each_undo_puts_one_back(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    put(
        &shop,
        &[
            cookie("blog.test", "draft", "made-up-draft", 4),
            cookie("pay.test", "till", "made-up-till", 5),
        ],
    );
    let all = kept(&shop);
    let mut app = opened(&shop, cx);

    app.click(("cookie-delete", SECOND));
    app.click_twice(("cookie-delete-domain", SECOND));
    let domains = |shop: &Shop| -> Vec<String> {
        let kept = kept(shop);
        let domains = kept.iter().filter_map(|text| text.split_once(' '));
        domains.map(|(domain, _)| domain.to_owned()).collect()
    };
    assert_eq!(domains(&shop), ["blog.test", "pay.test", "shop.test"]);
    app.click_twice(("cookie-delete", FIRST));
    assert_eq!(domains(&shop), ["blog.test", "pay.test"]);

    for left in [3, 4, 5] {
        app.click(("cookie-undo", FIRST));
        assert_eq!(kept(&shop).len(), left);
    }
    assert_eq!(kept(&shop), all);
    assert!(!app.has("cookie-deleted"));
}

#[gpui_kit::test]
fn the_second_click_on_save_deletes_nothing(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click(("cookie-edit", SECOND));
    app.click("cookie-save");
    for id in ["cookie-delete", "cookie-delete-domain"] {
        let place = app.find((id, FIRST)).bounds().center();
        second_click(&mut app, place);
        assert_eq!(kept(&shop), ALL, "{id}");
    }
    let place = app.find("cookies-delete-all").bounds().center();
    second_click(&mut app, place);
    assert_eq!(kept(&shop), ALL);
}

#[gpui_kit::test]
fn a_second_save_waits_for_the_first_and_the_flags_stay(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let scripts_of = "collections/shop/collection.yaml".parse().unwrap();
    let private = Cookie {
        private_to_scripts_of: Some(scripts_of),
        ..named(&shop, "session_id")
    };
    put(&shop, std::slice::from_ref(&private));
    let mut app = opened(&shop, cx);

    app.click(("cookie-edit", FIRST));
    assert_eq!(typed_in(&mut app, "cookie-name-field"), "session_id");
    write_in(&mut app, "cookie-name-field", "renamed");
    let sent = app.sent();
    click_before_the_answers(&mut app, "cookie-save");
    click_before_the_answers(&mut app, "cookie-save");
    app.settle();

    let saves = sent.take().into_iter();
    let saves = saves.filter(|sent| matches!(sent, Command::SaveCookie { .. }));
    assert_eq!(saves.count(), 1);
    assert!(!app.has("cookie-save"), "{:?}", app.texts());
    let renamed = named(&shop, "renamed");
    assert!(renamed.is_http_only);
    assert_eq!(renamed.same_site, private.same_site);
    assert_eq!(renamed.private_to_scripts_of, private.private_to_scripts_of);
}

#[gpui_kit::test]
fn a_late_save_leaves_the_form_that_came_after_it(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    for name in ["first", "co.th"] {
        app.click(("cookie-add-here", FIRST));
        app.write(name);
        if name == "co.th" {
            write_in(&mut app, "cookie-domain-field", name);
        }
        click_before_the_answers(&mut app, "cookie-save");
        click_before_the_answers(&mut app, "cookie-cancel");
        click_before_the_answers(&mut app, "cookie-add");
        write_before_the_answers(&mut app, "typed");
        app.settle();

        assert!(app.has("cookie-save"), "{name}: the late save closed it");
        assert_eq!(typed_in(&mut app, "cookie-name-field"), "typed");
        assert!(!app.has("cookie-alert"), "{name}");
        app.click("cookie-cancel");
    }
    assert!(kept(&shop).contains(&"shop.test first=".to_owned()));
}

#[gpui_kit::test]
fn text_typed_while_the_form_is_saved_stays_for_the_next_save(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);

    app.click(("cookie-add-here", FIRST));
    app.write("sid");
    click_before_the_answers(&mut app, "cookie-save");
    click_before_the_answers(&mut app, "cookie-name-field");
    write_before_the_answers(&mut app, "-2");
    app.settle();

    assert!(app.has("cookie-save"), "the save closed the form");
    assert_eq!(typed_in(&mut app, "cookie-name-field"), "sid-2");
    assert!(kept(&shop).contains(&"shop.test sid=".to_owned()));
    app.click("cookie-save");
    assert!(!app.has("cookie-save"));
    let now = kept(&shop);
    assert!(now.contains(&"shop.test sid-2=".to_owned()), "{now:?}");
    assert_eq!(now.len(), ALL.len() + 1, "{now:?}");
}

#[gpui_kit::test]
fn the_form_says_that_the_cookie_is_gone_and_does_not_make_it_again(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);
    let said = [
        "This cookie is no longer here, so nothing was saved. Press Cancel, then add it again",
        "ไม่มี cookie นี้แล้ว จึงยังไม่ได้บันทึก กด ยกเลิก แล้วเพิ่มใหม่",
    ];
    let session_id = named(&shop, "session_id");

    for (language, gone) in LANGUAGES.into_iter().zip(said) {
        open_in(&mut app, language);
        app.click(("cookie-edit", FIRST));
        let documents = &shop.workspace.documents;
        documents
            .change_cookies(&|jar| jar.remove(&session_id))
            .unwrap();
        write_in(&mut app, "cookie-name-field", "renamed");
        app.click("cookie-save");
        assert_eq!(app.label("cookie-alert"), gone);
        assert_eq!(kept(&shop), [ALL[0], ALL[2]]);
        put(&shop, std::slice::from_ref(&session_id));
        app.click("cookie-cancel");
    }
}

#[gpui_kit::test]
fn the_form_says_that_the_name_is_taken_and_the_other_cookie_stays(cx: &mut TestAppContext) {
    let shop = shop_with_cookies();
    let mut app = opened(&shop, cx);
    let said = [
        "shop.test already has a cookie with this name and path",
        "shop.test มี cookie ชื่อนี้ใน path นี้อยู่แล้ว",
    ];

    for (language, taken) in LANGUAGES.into_iter().zip(said) {
        open_in(&mut app, language);
        app.click(("cookie-edit", FIRST));
        write_in(&mut app, "cookie-name-field", "theme");
        app.click("cookie-save");
        assert_eq!(app.label("cookie-alert"), taken);
        assert_eq!(kept(&shop), ALL);
        app.click("cookie-cancel");
    }
}

fn is_in_sight(app: &mut Opened<'_>, id: (&'static str, usize)) -> bool {
    let list: Bounds<Pixels> = app.find("cookie-list").bounds();
    app.has(id) && list.contains(&app.find(id).bounds().center())
}

#[gpui_kit::test]
fn only_the_cookies_in_view_are_drawn(cx: &mut TestAppContext) {
    let shop = shop_with_many_cookies();
    let mut app = opened(&shop, cx);

    let drawn = app.labels();
    let drawn = drawn.iter().filter(|label| *label == DOTS).count();
    assert!((5..60).contains(&drawn), "{drawn} cookies are drawn");
    write_in(&mut app, "cookies-search", "c2999");
    assert!(app.says("c2999"), "{:?}", app.texts());
    assert!(is_in_sight(&mut app, ("cookie-name", FIRST)));
    write_in(&mut app, "cookies-search", "c");
    assert!(is_in_sight(&mut app, ("cookie-name", FIRST)));
    assert_eq!(app.label(("cookie-name", FIRST)), "c0");
}

#[gpui_kit::test]
fn the_keyboard_reaches_every_cookie_and_comes_back(cx: &mut TestAppContext) {
    let shop = Shop::usual();
    let cookies: Vec<Cookie> = (0..40)
        .map(|order| {
            let domain = format!("d{}.test", order / 10);
            cookie(&domain, &format!("c{order}"), "made-up", order)
        })
        .collect();
    put(&shop, &cookies);
    let mut app = opened(&shop, cx);
    resize(&mut app, SMALLEST);

    tab_to(&mut app, ("cookie-add-here", FIRST));
    let mut passed = Vec::new();
    for key in ["tab", "shift-tab"] {
        let ids: Vec<(&'static str, usize)> = (0..4)
            .flat_map(|domain| {
                let heading = ["cookie-add-here", "cookie-delete-domain"];
                let heading = heading.into_iter().map(move |id| (id, domain));
                let rows = (0..10).flat_map(move |row| {
                    ["cookie-eye", "cookie-edit", "cookie-delete"]
                        .map(|id| (id, domain * 10_000 + row))
                });
                heading.chain(rows)
            })
            .collect();
        let way: Vec<_> = if key == "tab" {
            ids.into_iter().skip(1).collect()
        } else {
            ids.into_iter().rev().skip(1).collect()
        };
        for id in way {
            app.press(key);
            assert!(app.has(id), "{key} does not draw {id:?}");
            assert!(app.is_focused(id), "{key} passes {id:?} by");
            assert!(is_in_sight(&mut app, id), "{key}: {id:?} is out of sight");
            passed.push(id);
        }
    }
    assert_eq!(passed.len(), 2 * 127);
}

#[gpui_kit::test]
fn a_delete_far_down_leaves_the_list_where_it_was(cx: &mut TestAppContext) {
    let shop = shop_with_many_cookies();
    let mut app = opened(&shop, cx);
    let middle = app.find("cookie-list").bounds().center();
    app.cx.simulate_event(gpui_kit::ScrollEvent {
        position: middle,
        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-2_000.))),
        ..gpui_kit::ScrollEvent::default()
    });
    app.settle();
    let row = (0..MANY)
        .find(|row| is_in_sight(&mut app, ("cookie-delete", *row)))
        .unwrap();
    assert!(row > 20, "the list did not scroll: {row}");

    app.click(("cookie-delete", row + 2));

    assert_eq!(kept(&shop).len(), DOMAINS * MANY - 1);
    assert!(is_in_sight(&mut app, ("cookie-delete", row + 2)));
}
