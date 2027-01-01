use resvg::tiny_skia::{Color, Pixmap, PremultipliedColorU8};

use super::super::Picture;
use super::{DrawnSvg, draw_svg, is_small_enough_to_decode};

fn svg(size: &str, inside: &str) -> Vec<u8> {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" {size}>{inside}</svg>"#
    )
    .into_bytes()
}

fn small(inside: &str) -> Vec<u8> {
    svg(r#"width="40" height="30""#, inside)
}

fn pixels(drawn: &DrawnSvg) -> Pixmap {
    Pixmap::decode_png(&drawn.png).expect("a picture is a PNG")
}

fn has_red(drawn: &DrawnSvg) -> bool {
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

#[test]
fn a_plain_picture_is_drawn_twice_as_sharp() {
    let drawn = draw_svg(small(r##"<rect width="40" height="30" fill="#f00"/>"##)).expect("drawn");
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
    let path = file.display().to_string();
    let address = ["file:", "", &path].join("/");
    let name = r#"width="40" height="30""#;
    let inner = small(&format!(r#"<image href="{path}" {name}/>"#));
    let nested = base64(&inner);
    for naming in [
        format!(r#"<image href="{path}" {name}/>"#),
        format!(r#"<image xlink:href="{path}" {name}/>"#),
        format!(r#"<image href="{address}" {name}/>"#),
        format!(r#"<image href="data:image/svg+xml;base64,{nested}" {name}/>"#),
        format!(r#"<image href="data:text/plain;base64,{nested}" {name}/>"#),
        format!(
            r#"<filter id="f"><feImage href="{path}"/></filter><rect {name} filter="url(#f)"/>"#
        ),
    ] {
        let drawn = draw_svg(small(&naming)).expect("the rest is drawn");
        assert!(!has_red(&drawn), "{naming}");
    }
}

#[test]
fn a_picture_it_carries_is_drawn() {
    let red = base64(&red_png());
    let carried = format!(r#"<image href="data:image/png;base64,{red}" width="40" height="30"/>"#);
    assert!(has_red(&draw_svg(small(&carried)).expect("drawn")));
}

#[test]
fn words_are_drawn() {
    let words = r#"<text x="2" y="20" fill="red" font-family="made-up" font-size="20">Hมา</text>"#;
    assert!(has_red(&draw_svg(small(words)).expect("drawn")));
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
    assert!(has_red(&draw_svg(small(usual)).expect("drawn")));
}

#[test]
fn an_enormous_picture_is_drawn_small() {
    let size = r#"width="1000000" height="1000000""#;
    let red = r#"<rect width="1000000" height="1000000" fill="red"/>"#;
    let drawn = draw_svg(svg(size, red)).expect("drawn");
    let pixels = pixels(&drawn);
    assert!(pixels.width() * pixels.height() < 8_100_000);
    assert!(drawn.width <= 4096. && drawn.height <= 4096.);
    assert!(has_red(&drawn));
}

fn with_entities(entities: &str, inside: &str) -> Vec<u8> {
    let inside = small(inside);
    [format!("<!DOCTYPE svg [{entities}]>").into_bytes(), inside].concat()
}

#[test]
fn a_picture_of_an_old_drawing_program_is_drawn() {
    let red = r#"<rect width="9" height="9" fill="red"/>"#;
    let named = r#"<!ENTITY red "red"><!ENTITY made_up "urn:made-up:a">"#;
    let uses = r#"<g id="&made_up;"><rect width="9" height="9" fill="&red;"/></g>"#;
    assert!(has_red(
        &draw_svg(with_entities(named, uses)).expect("drawn")
    ));
    let usual = r#"<!DOCTYPE svg SYSTEM "made-up.dtd">"#;
    let whole = [usual.as_bytes().to_vec(), small(red)].concat();
    assert!(has_red(&draw_svg(whole).expect("drawn")));
}

#[test]
fn a_style_for_one_part_does_not_count_for_the_others() {
    let usual = r##"<style>#hero{mask:url(#m)} rect.a{fill:url(#g)} path{clip-path:url(#c)}</style>
        <linearGradient id="g"><stop stop-color="red"/></linearGradient>
        <mask id="m"><rect width="40" height="30" fill="#fff"/></mask>
        <clipPath id="c"><rect width="40" height="30"/></clipPath>
        <g id="top"><a href="#top"><rect id="hero" class="a" width="40" height="30"/></a>
        <animate href="#top"/></g><path d="M0 0h9v9"/>
        <clipPath id="both"><rect width="9" height="9"/></clipPath>
        <g id="both" clip-path="url(#both)"><rect width="9" height="9"/></g>"##;
    assert!(has_red(&draw_svg(small(usual)).expect("drawn")));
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
        assert!(draw_svg(broken.to_vec()).is_none());
    }
}

#[test]
fn a_usual_picture_is_decoded() {
    assert!(is_small_enough_to_decode(&red_png()));
}

#[test]
fn styles_for_the_dark_and_for_the_pointer_do_not_stop_a_picture() {
    let usual = r##"<style>@media (prefers-color-scheme: dark){.a{fill:url(#d)}}
        .btn:hover{filter:url(#f)}</style>
        <linearGradient id="d"><stop stop-color="blue"/></linearGradient>
        <filter id="f"><feGaussianBlur stdDeviation="1"/></filter>
        <g class="btn"><rect class="a" width="40" height="30" fill="red"/></g>"##;
    assert!(has_red(&draw_svg(small(usual)).expect("drawn")));
}

#[test]
fn a_clip_path_whose_id_is_used_twice_is_drawn() {
    let usual = r##"<clipPath id="c"><rect width="30" height="30"/></clipPath>
        <clipPath id="c"><rect width="20" height="20"/></clipPath>
        <rect width="40" height="30" fill="red" clip-path="url(#c)"/>"##;
    assert!(has_red(&draw_svg(small(usual)).expect("drawn")));
}

#[test]
fn a_costly_picture_is_drawn_less_sharp() {
    let size = r#"width="2000" height="2000""#;
    let red = format!(r#"<rect {size} fill="red"/>"#);
    let layers = 10;
    let costly = format!(
        "{}{red}{}",
        r#"<g opacity=".99">"#.repeat(layers),
        "</g>".repeat(layers)
    );
    let plain = draw_svg(svg(size, &red)).expect("drawn");
    let costly = draw_svg(svg(size, &costly)).expect("drawn");
    assert_eq!((costly.width, costly.height), (plain.width, plain.height));
    assert_eq!(pixels(&costly).width(), pixels(&plain).width().div_ceil(2));
    assert!(has_red(&costly));
}

#[test]
fn a_picture_that_costs_too_much_at_every_size_is_refused() {
    let all = r#"width="4000" height="2000""#;
    let endless = format!(
        r#"<filter id="f"><feTurbulence numOctaves="2000000000"/></filter><rect {all} filter="url(#f)"/>"#
    );
    assert!(draw_svg(svg(all, &endless)).is_none());
}

#[test]
fn a_drawn_picture_that_claims_to_be_enormous_is_not_shown() {
    let of = |png: &[u8]| {
        Picture::of_an_svg(Some(DrawnSvg {
            png: png.to_vec(),
            width: 40.,
            height: 30.,
        }))
    };
    let enormous = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\xea`\x00\x00\xea`\x08\x06\x00\x00\x00\
        \x80\xd2uB\x00\x00\x00\x00IDAT5\xaf\x06\x1e";
    assert!(matches!(of(enormous), Picture::NotPossible));
    assert!(matches!(of(&red_png()), Picture::Drawn { .. }));
}
