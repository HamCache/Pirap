#[expect(dead_code, reason = "the program uses the other half")]
#[path = "../src/svg.rs"]
mod svg;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use pirap_ui::screens::request::DrawnSvg;
use svg::{Drawer, OPTION};

const PIRAP: &str = env!("CARGO_BIN_EXE_pirap");
const LONGEST: Duration = Duration::from_secs(15);
const MOST_MEMORY: u64 = 1_500_000_000;
const LEVELS: usize = 9;
const A_SHAPE: &str = r#"width="9" height="9""#;

fn in_an_svg(attributes: &str, inside: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {attributes}>{inside}</svg>"#)
}

fn small(inside: &str) -> String {
    in_an_svg(r#"width="40" height="30""#, inside)
}

fn usual() -> String {
    small(r#"<rect width="40" height="30" fill="red"/>"#)
}

fn pirap() -> Drawer {
    Drawer::new(PathBuf::from(PIRAP), [OPTION], LONGEST)
}

fn is_drawn(drawn: Option<&DrawnSvg>) -> bool {
    drawn.is_some_and(|drawn| {
        (drawn.width, drawn.height) == (40., 30.) && drawn.png.starts_with(b"\x89PNG")
    })
}

struct Measured {
    report: tempfile::NamedTempFile,
    drawer: Drawer,
}

impl Measured {
    fn pirap() -> Self {
        let report = tempfile::NamedTempFile::new().expect("a temporary file");
        let path = report.path().to_str().expect("a path of letters");
        let arguments = ["-l", "-o", path, PIRAP, OPTION];
        let drawer = Drawer::new(PathBuf::from("/usr/bin/time"), arguments, LONGEST);
        Self { report, drawer }
    }

    fn peak_memory(&self) -> u64 {
        let report = std::fs::read_to_string(self.report.path()).expect("a report");
        let line = report
            .lines()
            .find(|line| line.contains("maximum resident set size"));
        line.and_then(|line| line.split_whitespace().next()?.parse().ok())
            .unwrap_or_else(|| panic!("the process did not end by itself: {report}"))
    }

    fn is_running(&self) -> bool {
        is_running(self.report.path())
    }
}

fn is_running(marker: &Path) -> bool {
    let found = Command::new("/usr/bin/pgrep")
        .arg("-f")
        .arg(marker)
        .status();
    found.expect("pgrep runs").success()
}

fn ends_in_time(name: &str, svg: String) {
    let measured = Measured::pirap();
    let (length, started) = (svg.len(), Instant::now());
    let drawn = measured.drawer.draw(svg.into_bytes());
    let took = started.elapsed();
    let memory = measured.peak_memory();
    println!(
        "{name}: {length} bytes, {took:.1?}, {} MB, {}",
        memory / 1_000_000,
        if drawn.is_some() {
            "drawn"
        } else {
            "no picture"
        }
    );
    assert!(took < LONGEST, "{name} took {took:?}");
    assert!(memory < MOST_MEMORY, "{name} used {memory} bytes");
    assert!(!measured.is_running(), "{name} left a process behind");
    let next = measured.drawer.draw(usual().into_bytes());
    assert!(is_drawn(next.as_ref()), "the next picture after {name}");
}

fn levels(first: &str, next: impl Fn(usize) -> String) -> String {
    let nested: String = (1..=LEVELS).map(next).collect();
    format!("{first}{nested}")
}

fn nested_masks() -> String {
    let first = format!(r#"<mask id="n0"><rect {A_SHAPE}/></mask>"#);
    levels(&first, |level| {
        let inner = format!(r#"<rect {A_SHAPE} mask="url(#n{})"/>"#, level - 1).repeat(10);
        format!(r#"<mask id="n{level}">{inner}</mask>"#)
    })
}

fn that_is_used(masks: &str) -> String {
    format!(r#"{masks}<rect {A_SHAPE} mask="url(#n{LEVELS})"/>"#)
}

fn masks_by_a_class(before: &str) -> String {
    let first = format!(r#"<mask id="n0"><rect {A_SHAPE}/></mask>"#);
    let masks = levels(&first, |level| {
        let inner = level - 1;
        let shapes = format!(r#"<rect class="c{inner}" {A_SHAPE}/>"#).repeat(10);
        format!(
            r#"<style>{before}.c{inner}{{mask:url(#n{inner})}}</style><mask id="n{level}">{shapes}</mask>"#
        )
    });
    that_is_used(&masks)
}

#[test]
fn nested_masks_end_in_time() {
    let masks = nested_masks();
    ends_in_time("1 nested masks", small(&that_is_used(&masks)));
    let light: String = (0..=LEVELS).fold(String::new(), |mut all, level| {
        let _ = write!(all, r#"<x id="n{level}"/>"#);
        all
    });
    let twice = that_is_used(&format!("{masks}{light}"));
    ends_in_time("2 a second element with the id", small(&twice));
    let size = r#"width="40" height="30" xmlns:f="urn:f""#;
    let in_a_namespace = that_is_used(&masks).replace(" id=\"", " f:id=\"x\" id=\"");
    ends_in_time("2 an id of a namespace", in_an_svg(size, &in_a_namespace));
}

#[test]
fn masks_by_a_style_end_in_time() {
    ends_in_time("masks by a class", small(&masks_by_a_class("")));
    let after_another = masks_by_a_class(".a{fill:red} @media .b{} ");
    ends_in_time("masks after an odd style", small(&after_another));
    let unfinished = format!("<style>/*</style>{}", masks_by_a_class(""));
    ends_in_time("masks after an unfinished style", small(&unfinished));
}

#[test]
fn nested_links_and_markers_end_in_time() {
    let uses = levels(r#"<g id="n0"><path d="M0 0h9v9"/></g>"#, |level| {
        let inner = format!(r##"<use href="#n{}"/>"##, level - 1).repeat(10);
        format!(r#"<g id="n{level}">{inner}</g>"#)
    });
    let uses = format!(r##"<defs>{uses}</defs><use href="#n{LEVELS}"/>"##);
    ends_in_time("3 nested uses", small(&uses));
    let path = r#"<path d="M0 0h9v9" stroke="red"/>"#;
    let markers = levels(&format!(r#"<marker id="n0">{path}</marker>"#), |level| {
        let inner = path.repeat(10);
        let below = level - 1;
        format!(r#"<marker id="n{level}"><g marker-start="url(#n{below})">{inner}</g></marker>"#)
    });
    let markers = format!(r#"{markers}<g marker-start="url(#n{LEVELS})">{path}</g>"#);
    ends_in_time("9 nested markers", small(&markers));
    let marker = format!(
        r#"<marker id="m">{}</marker>"#,
        "<path d='M0 0h9v9'/>".repeat(200)
    );
    let line = format!(
        r#"{marker}<path stroke="red" marker-mid="url(#m)" d="M0 0{}"/>"#,
        "h1v1".repeat(5_000)
    );
    ends_in_time("many markers on a line", small(&line));
}

#[test]
fn costly_styles_end_in_time() {
    let deep = format!("{}{}", "<g>".repeat(500), "</g>".repeat(500));
    let rule = format!("<style>x{}{{fill:red}}</style>", " g".repeat(8));
    ends_in_time("4 a rule for deep groups", small(&format!("{rule}{deep}")));
    let rule = format!(
        "<style>{}{{{}}}</style><a/>",
        vec!["a"; 5_000].join(","),
        "a:b;".repeat(100_000)
    );
    ends_in_time("5 many selectors and declarations", small(&rule));
}

fn with_entities(entities: &str, inside: &str) -> String {
    format!("<!DOCTYPE svg [{entities}]>{}", small(inside))
}

fn a_short_name(mut number: usize) -> String {
    let mut name = String::from("e");
    while number > 0 {
        name.extend(char::from_digit((number % 36) as u32, 36));
        number /= 36;
    }
    name
}

#[test]
fn entities_end_in_time() {
    let long = format!(r#"<!ENTITY a "{}">"#, "a".repeat(500_000));
    let named = format!(r#"<rect {A_SHAPE} class="{}"/>"#, "&a;".repeat(100_000));
    ends_in_time("6 a long entity", with_entities(&long, &named));
    let empty: String = (0..500_000).fold(String::new(), |mut all, number| {
        let _ = write!(all, r#"<!ENTITY {} "">"#, a_short_name(number));
        all
    });
    let named = format!(r#"<rect class="{}"/>"#, "&z;".repeat(2_000_000));
    let last = with_entities(&format!(r#"{empty}<!ENTITY z "">"#), &named);
    ends_in_time("6 many empty entities", last);
    let unfinished = format!("<!DOCTYPE svg [{}", "<!ENTITY".repeat(2_000_000));
    ends_in_time("8 unfinished entities", unfinished);
}

#[test]
fn many_elements_end_in_time() {
    let masked = format!(
        r#"<mask id="m">{}</mask><g id="b">{}</g><rect {A_SHAPE} mask="url(#m)"/>"#,
        r#"<g mask="url(#b)"/>"#.repeat(130_000),
        "<g/>".repeat(130_000)
    );
    ends_in_time("7 many masks of many groups", small(&masked));
    for depth in [900, 20_000] {
        let deep = format!("{}{}", "<g>".repeat(depth), "</g>".repeat(depth));
        ends_in_time(&format!("10 {depth} nested groups"), small(&deep));
    }
    let around = format!(
        "{}<rect {A_SHAPE}/>{}",
        "<g>".repeat(20_000),
        "</g>".repeat(20_000)
    );
    ends_in_time("10 a shape in 20000 groups", small(&around));
    let itself = r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>"##;
    ends_in_time("a picture that uses itself", small(itself));
}

#[test]
fn many_letters_end_in_time() {
    let letters = format!(r#"<text y="9">{}</text>"#, "aก".repeat(200_000));
    ends_in_time("many letters", small(&letters));
    let texts = r#"<text y="9">a</text>"#.repeat(100_000);
    ends_in_time("many texts", small(&texts));
}

#[test]
fn costly_effects_end_in_time() {
    let all = r#"width="4000" height="2000""#;
    let filtered =
        |step: &str| format!(r#"<filter id="f">{step}</filter><rect {all} filter="url(#f)"/>"#);
    let pattern = format!(
        r#"<pattern id="p" width="90000" height="90000" patternUnits="userSpaceOnUse"><rect {all}/></pattern><rect {all} fill="url(#p)"/>"#
    );
    let layers = format!(
        "{}<rect {all}/>{}",
        r#"<g opacity=".9">"#.repeat(300),
        "</g>".repeat(300)
    );
    for (name, effect) in [
        (
            "10 a wide effect",
            filtered(r#"<feMorphology operator="dilate" radius="900"/>"#),
        ),
        (
            "10 endless noise",
            filtered(r#"<feTurbulence numOctaves="2000000000"/>"#),
        ),
        ("10 many steps", filtered(&"<feFlood/>".repeat(400))),
        ("10 a large pattern", pattern),
        ("10 many layers", layers),
    ] {
        ends_in_time(name, in_an_svg(all, &effect));
    }
}

#[test]
fn a_usual_picture_comes_back_from_the_program() {
    let drawer = pirap();
    let words = r#"<text x="2" y="20" fill="red" font-size="20">Hมา</text>"#;
    for svg in [usual(), small(words)] {
        assert!(is_drawn(drawer.draw(svg.into_bytes()).as_ref()));
    }
    assert!(drawer.draw(b"<svg".to_vec()).is_none());
}

#[test]
fn words_are_drawn_with_the_fonts_of_the_mac() {
    let drawer = pirap();
    let with = |words: &str| {
        let text = format!(r#"<text x="2" y="20" fill="red" font-size="20">{words}</text>"#);
        let drawn = drawer.draw(small(&text).into_bytes());
        drawn.expect("drawn").png
    };
    let nothing = with("");
    assert_ne!(with("H"), nothing);
    assert_ne!(with("มา"), nothing);
}

fn a_program(script: &str, longest_wait: Duration) -> Drawer {
    Drawer::new(PathBuf::from("/bin/sh"), ["-c", script], longest_wait)
}

#[test]
fn a_program_that_does_not_end_is_ended() {
    let marker = format!("{}.5", 500_000 + std::process::id());
    let drawer = a_program(&format!("exec sleep {marker}"), Duration::from_millis(500));
    let started = Instant::now();
    assert!(drawer.draw(vec![b'a'; 1_000_000]).is_none());
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!is_running(Path::new(&marker)));
}

#[test]
fn an_answer_that_is_too_large_is_refused() {
    let drawer = a_program("exec /usr/bin/yes", LONGEST);
    let started = Instant::now();
    assert!(drawer.draw(usual().into_bytes()).is_none());
    assert!(started.elapsed() < LONGEST);
}

#[test]
fn a_wrong_answer_is_no_picture() {
    let sides = r"\000\000\040\102\000\000\360\101";
    let right = a_program(&format!("printf '{sides}PNG'"), LONGEST);
    let drawn = right.draw(Vec::new()).expect("an answer");
    assert_eq!((drawn.width, drawn.height), (40., 30.));
    assert_eq!(drawn.png, b"PNG");
    for wrong in [
        "exit 0".to_owned(),
        "printf abc".to_owned(),
        format!("printf '{sides}PNG'; exit 1"),
        r"printf '\000\000\300\177\000\000\360\101PNG'".to_owned(),
        r"printf '\000\000\000\000\000\000\360\101PNG'".to_owned(),
    ] {
        assert!(
            a_program(&wrong, LONGEST).draw(Vec::new()).is_none(),
            "{wrong}"
        );
    }
    let missing = Drawer::new(PathBuf::from("/made-up/pirap"), [OPTION], LONGEST);
    assert!(missing.draw(Vec::new()).is_none());
}

#[test]
fn the_program_gets_only_where_the_fonts_are() {
    let only_home =
        "test \"$(/usr/bin/env | grep -v -e ^HOME= -e ^PWD= -e ^SHLVL= -e ^_= | wc -l)\" -eq 0";
    let answer = r"printf '\000\000\040\102\000\000\360\101PNG'";
    let drawer = a_program(&format!("{only_home} && {answer}"), LONGEST);
    assert!(std::env::vars_os().count() > 1);
    assert!(drawer.draw(Vec::new()).is_some());
}
