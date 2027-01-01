use std::time::{Duration, Instant};

use resvg::tiny_skia::{Color, Pixmap, PremultipliedColorU8};

use super::{Drawn, drawn, is_small_enough_to_decode};

const LONGEST: Duration = Duration::from_secs(90);

fn svg(size: &str, inside: &str) -> Vec<u8> {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" {size}>{inside}</svg>"#
    )
    .into_bytes()
}

fn small(inside: &str) -> Vec<u8> {
    svg(r#"width="40" height="30""#, inside)
}

fn pixels(drawn: &Drawn) -> Pixmap {
    Pixmap::decode_png(&drawn.png).expect("a picture is a PNG")
}

fn has_red(drawn: &Drawn) -> bool {
    let is_red = |pixel: &PremultipliedColorU8| pixel.red() > 200 && pixel.green() < 50;
    pixels(drawn).pixels().iter().any(is_red)
}

fn red_png() -> Vec<u8> {
    let mut red = Pixmap::new(4, 4).expect("a small picture");
    red.fill(Color::from_rgba8(255, 0, 0, 255));
    red.encode_png().expect("a PNG")
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let letters = bytes.chunks(3).flat_map(|three| {
        let all = three
            .iter()
            .chain([0, 0].iter())
            .take(3)
            .fold(0, |all, byte| all << 8 | usize::from(*byte));
        (0..4).map(move |place| match place <= three.len() {
            true => char::from(LETTERS[all >> (18 - 6 * place) & 63]),
            false => '=',
        })
    });
    letters.collect()
}

fn is_refused_soon(svg: Vec<u8>) -> bool {
    let started = Instant::now();
    let is_refused = drawn(svg).is_none();
    assert!(started.elapsed() < LONGEST, "{:?}", started.elapsed());
    is_refused
}

#[test]
fn a_plain_picture_is_drawn_twice_as_sharp() {
    let drawn = drawn(small(r##"<rect width="40" height="30" fill="#f00"/>"##)).expect("drawn");
    assert_eq!((drawn.width, drawn.height), (40., 30.));
    let pixels = pixels(&drawn);
    assert_eq!((pixels.width(), pixels.height()), (80, 60));
    assert!(has_red(&drawn));
}

#[test]
fn the_pixels_of_a_file_it_names_are_not_drawn() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let file = folder.path().join("made-up.png");
    std::fs::write(&file, red_png()).expect("a picture is written");
    let path = file.display();
    let name = r#"width="40" height="30""#;
    let inner = small(&format!(r#"<image href="{path}" {name}/>"#));
    let nested = base64(&inner);
    for naming in [
        format!(r#"<image href="{path}" {name}/>"#),
        format!(r#"<image xlink:href="{path}" {name}/>"#),
        format!(r#"<image href="file://{path}" {name}/>"#),
        format!(r#"<image href="data:image/svg+xml;base64,{nested}" {name}/>"#),
        format!(r#"<image href="data:text/plain;base64,{nested}" {name}/>"#),
        format!(
            r#"<filter id="f"><feImage href="{path}"/></filter><rect {name} filter="url(#f)"/>"#
        ),
    ] {
        let drawn = drawn(small(&naming)).expect("the rest is drawn");
        assert!(!has_red(&drawn), "{naming}");
    }
}

#[test]
fn a_picture_it_carries_is_drawn() {
    let red = base64(&red_png());
    let carried = format!(r#"<image href="data:image/png;base64,{red}" width="40" height="30"/>"#);
    assert!(has_red(&drawn(small(&carried)).expect("drawn")));
}

#[test]
fn words_are_drawn() {
    let words = r#"<text x="2" y="20" fill="red" font-family="made-up" font-size="20">Hมา</text>"#;
    assert!(has_red(&drawn(small(words)).expect("drawn")));
}

#[test]
fn usual_styles_and_effects_are_drawn() {
    let usual = r##"<style>/* .b{} */ .a{fill:url(#g)} .b,.c{clip-path:url(#c)}</style>
        <defs><linearGradient id="g"><stop stop-color="red"/></linearGradient>
        <clipPath id="c"><rect width="30" height="30"/></clipPath>
        <filter id="s"><feGaussianBlur stdDeviation="1"/></filter>
        <pattern id="p" width="4" height="4" patternUnits="userSpaceOnUse"><path d="M0 0h2v2z"/></pattern></defs>
        <g class="b"><rect id="r" class="a" width="40" height="30"/></g>
        <use href="#r" filter="url(#s)"/><rect width="9" height="9" fill="url(#p)"/>
        <path d="M0 5H40" stroke="red" stroke-dasharray="2 1"/>"##;
    assert!(has_red(&drawn(small(usual)).expect("drawn")));
}

#[test]
fn an_enormous_picture_is_drawn_small() {
    let size = r#"width="1000000" height="1000000""#;
    let red = r#"<rect width="1000000" height="1000000" fill="red"/>"#;
    let drawn = drawn(svg(size, red)).expect("drawn");
    let pixels = pixels(&drawn);
    assert!(pixels.width() * pixels.height() < 8_100_000);
    assert!(drawn.width <= 4096. && drawn.height <= 4096.);
    assert!(has_red(&drawn));
}

fn each_uses_the_last(levels: usize, first: &str, next: impl Fn(usize) -> String) -> Vec<u8> {
    let nested: String = (1..=levels).map(next).collect();
    small(&format!("<defs>{first}{nested}</defs>"))
}

#[test]
fn what_grows_with_every_level_is_refused() {
    let uses = each_uses_the_last(9, r#"<g id="n0"><path d="M0 0h9v9"/></g>"#, |level| {
        let last = format!(r##"<use href="#n{}"/>"##, level - 1).repeat(10);
        format!(r#"<g id="n{level}">{last}</g>"#)
    });
    let masks = each_uses_the_last(
        9,
        r#"<mask id="n0"><rect width="9" height="9"/></mask>"#,
        |level| {
            let last = format!(
                r#"<rect width="9" height="9" mask="url(#n{})"/>"#,
                level - 1
            )
            .repeat(10);
            format!(r#"<mask id="n{level}">{last}</mask>"#)
        },
    );
    let styled = each_uses_the_last(
        9,
        r#"<mask id="n0"><rect width="9" height="9"/></mask>"#,
        |level| {
            let rule = format!("<style>.c{level}{{mask:url(#n{})}}</style>", level - 1);
            let last = format!(r#"<rect class="c{level}" width="9" height="9"/>"#).repeat(10);
            format!(r#"{rule}<mask id="n{level}">{last}</mask>"#)
        },
    );
    for nested in [uses, masks, styled] {
        assert!(is_refused_soon(nested));
    }
}

#[test]
fn many_markers_on_a_long_line_are_refused() {
    let marker = format!(
        r#"<marker id="m">{}</marker>"#,
        "<path d='M0 0h9v9'/>".repeat(200)
    );
    let line = format!(
        r#"<path marker-mid="url(#m)" d="M0 0{}"/>"#,
        "h1v1".repeat(5000)
    );
    assert!(is_refused_soon(small(&format!("{marker}{line}"))));
}

#[test]
fn a_very_deep_picture_is_refused() {
    let deep = format!("{}{}", "<g>".repeat(900), "</g>".repeat(900));
    assert!(is_refused_soon(small(&deep)));
}

#[test]
fn costly_effects_are_refused() {
    let size = r#"width="4000" height="2000""#;
    let all = r#"width="4000" height="2000""#;
    let filtered =
        |step: &str| format!(r#"<filter id="f">{step}</filter><rect {all} filter="url(#f)"/>"#);
    for effect in [
        filtered(r#"<feMorphology operator="dilate" radius="900"/>"#),
        filtered(r#"<feTurbulence numOctaves="2000000000"/>"#),
        filtered(&"<feFlood/>".repeat(400)),
        format!(
            r#"<pattern id="p" width="90000" height="90000" patternUnits="userSpaceOnUse"><rect {all}/></pattern><rect {all} fill="url(#p)"/>"#
        ),
        format!(
            "{}<rect {all}/>{}",
            r#"<g opacity=".9">"#.repeat(300),
            "</g>".repeat(300)
        ),
    ] {
        assert!(is_refused_soon(svg(size, &effect)), "{}", &effect[..60]);
    }
}

#[test]
fn what_is_packed_or_broken_is_refused() {
    for broken in [
        &b"\x1f\x8b\x08\0made-up"[..],
        b"",
        b"<svg",
        b"\xff\xfe",
        b"<p/>",
    ] {
        assert!(drawn(broken.to_vec()).is_none());
    }
}

#[test]
fn a_usual_picture_is_decoded() {
    assert!(is_small_enough_to_decode(&red_png()));
}

#[test]
fn too_many_letters_are_refused() {
    let words = format!("<text>{}</text>", "a".repeat(20_001));
    assert!(drawn(small(&words)).is_none());
    let used = format!(
        r##"<text id="t"><tspan>{}</tspan></text>{}"##,
        "a".repeat(5_000),
        r##"<use href="#t"/>"##.repeat(4)
    );
    assert!(drawn(small(&used)).is_none());
}

#[test]
fn too_many_texts_are_refused() {
    assert!(drawn(small(&"<text>a</text>".repeat(2_001))).is_none());
    let masked = format!(
        r#"<mask id="m">{}</mask>{}"#,
        "<text>a</text>".repeat(50),
        r#"<rect width="9" height="9" mask="url(#m)"/>"#.repeat(41)
    );
    assert!(drawn(small(&masked)).is_none());
}
