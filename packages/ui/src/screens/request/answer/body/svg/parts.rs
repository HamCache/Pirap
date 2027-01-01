use std::collections::{HashMap, HashSet};

use resvg::usvg::roxmltree::{Document, Node, NodeId};

const MOST_PARTS: u64 = 500_000;
const MOST_LETTERS: u64 = 20_000;
const MOST_TEXTS: u64 = 2_000;
const DEEPEST: u32 = 512;
const MOST_STYLE_CHECKS: u64 = 50_000_000;
const DRAWS_TEXT: [&str; 4] = ["text", "tspan", "textPath", "a"];
const LINKS: [&str; 9] = [
    "use",
    "image",
    "feImage",
    "filter",
    "pattern",
    "linearGradient",
    "radialGradient",
    "textPath",
    "tref",
];
const PAINTS: [&str; 6] = [
    "mask",
    "clipPath",
    "filter",
    "pattern",
    "linearGradient",
    "radialGradient",
];
const MOST_BYTES_OF_ENTITIES: usize = 4 * 1024 * 1024;
const BYTES_IN_A_PART: usize = 64;
const POINTS_OF_A_SHAPE: u64 = 8;

#[derive(Clone, Copy, Default)]
struct Weight {
    elements: u64,
    points: u64,
    parts: u64,
    letters: u64,
    texts: u64,
    depth: u32,
}

impl Weight {
    fn hold(&mut self, inner: Self) {
        self.elements = self.elements.saturating_add(inner.elements);
        self.points = self.points.saturating_add(inner.points);
        self.parts = self.parts.saturating_add(inner.parts);
        self.letters = self.letters.saturating_add(inner.letters);
        self.texts = self.texts.saturating_add(inner.texts);
        self.depth = self.depth.max(inner.depth.saturating_add(1));
    }

    fn is_too_much(&self) -> bool {
        self.parts > MOST_PARTS
            || self.letters > MOST_LETTERS
            || self.texts > MOST_TEXTS
            || self.depth > DEEPEST
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Chosen<'a> {
    Id(&'a str),
    Class(&'a str),
    Tag(&'a str),
    Any,
}

impl<'a> Chosen<'a> {
    fn by(selector: &'a str) -> Self {
        let selector = selector.trim();
        let last = selector
            .rsplit([' ', '\n', '\r', '\t', '>', '+', '~'])
            .next();
        let last = last.unwrap_or_default();
        let is_of_a_name = |letter: char| letter.is_alphanumeric() || "_-.#".contains(letter);
        if last.is_empty() || selector.starts_with('@') || !last.chars().all(is_of_a_name) {
            return Self::Any;
        }
        let after = |mark| {
            let (_, rest) = last.split_once(mark)?;
            rest.split(['.', '#'])
                .next()
                .filter(|name| !name.is_empty())
        };
        match (after('#'), after('.')) {
            (Some(id), _) => Self::Id(id),
            (None, Some(class)) => Self::Class(class),
            (None, None) if last.contains(['.', '#']) => Self::Any,
            (None, None) => Self::Tag(last),
        }
    }
}

#[derive(Default)]
struct Styles<'a> {
    references: HashMap<Chosen<'a>, Vec<&'a str>>,
    rules: u64,
}

impl<'a> Styles<'a> {
    fn read(&mut self, sheet: &'a str) {
        for rule in sheet.split('}') {
            self.rules += 1;
            let (selectors, body) = rule.rsplit_once('{').unwrap_or(("", rule));
            self.rules += selectors.matches(',').count() as u64;
            let named: Vec<&str> = references(body).collect();
            if named.is_empty() {
                continue;
            }
            let chosen: HashSet<Chosen> = selectors.split([',', '{']).map(Chosen::by).collect();
            for chosen in chosen {
                self.references.entry(chosen).or_default().extend(&named);
            }
        }
    }

    fn of(&self, chosen: Chosen<'a>) -> impl Iterator<Item = &'a str> {
        self.references.get(&chosen).into_iter().flatten().copied()
    }
}

fn references(text: &str) -> impl Iterator<Item = &str> {
    text.split("url(").skip(1).filter_map(|rest| {
        let rest = rest.trim_start_matches(|letter: char| {
            letter.is_whitespace() || letter == '"' || letter == '\''
        });
        let id = rest.strip_prefix('#')?;
        id.split(['"', '\'', ')']).next().map(str::trim)
    })
}

struct Scale<'a, 'input> {
    named: HashMap<&'a str, Vec<Node<'a, 'input>>>,
    styles: Styles<'a>,
    known: HashMap<NodeId, Option<Weight>>,
    known_by_name: HashMap<(&'a str, Use), Option<Weight>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Use {
    Linked,
    OnEachElement,
    OnEachPoint,
}

impl Use {
    fn takes(self, tag: &str) -> bool {
        match self {
            Self::Linked => true,
            Self::OnEachElement => PAINTS.contains(&tag),
            Self::OnEachPoint => tag == "marker",
        }
    }
}

impl<'a, 'input> Scale<'a, 'input> {
    fn weigh(&mut self, node: Node<'a, 'input>, level: u32) -> Option<Weight> {
        if let Some(known) = self.known.get(&node.id()) {
            return *known;
        }
        if level > DEEPEST {
            return None;
        }
        self.known.insert(node.id(), None);
        let mut weight = Self::alone(node);
        for child in node.children() {
            weight.hold(self.weigh(child, level + 1)?);
        }
        if LINKS.contains(&node.tag_name().name()) {
            let links = node.attributes().filter(|link| link.name() == "href");
            for id in links.filter_map(|link| link.value().trim().strip_prefix('#')) {
                weight.hold(self.weigh_all_named(id, Use::Linked, level)?);
            }
        }
        for id in self.referred_by(node) {
            for (how, times) in [
                (Use::OnEachElement, weight.elements),
                (Use::OnEachPoint, weight.points),
            ] {
                let inner = self.weigh_all_named(id, how, level)?;
                weight.hold(Weight {
                    elements: 0,
                    points: 0,
                    parts: inner.parts.saturating_mul(times),
                    letters: inner.letters.saturating_mul(times),
                    texts: inner.texts.saturating_mul(times),
                    depth: inner.depth,
                });
            }
            if weight.is_too_much() {
                return None;
            }
        }
        if weight.is_too_much() {
            return None;
        }
        self.known.insert(node.id(), Some(weight));
        Some(weight)
    }

    fn weigh_all_named(&mut self, id: &'a str, how: Use, level: u32) -> Option<Weight> {
        if let Some(known) = self.known_by_name.get(&(id, how)) {
            return *known;
        }
        self.known_by_name.insert((id, how), None);
        let named = self.named.get(id).cloned().unwrap_or_default();
        let mut all = Weight::default();
        for target in named {
            if how.takes(target.tag_name().name()) {
                all.hold(self.weigh(target, level + 1)?);
            }
        }
        self.known_by_name.insert((id, how), Some(all));
        Some(all)
    }

    fn alone(node: Node<'a, 'input>) -> Weight {
        let written: usize = node
            .attributes()
            .map(|attribute| attribute.value())
            .filter(|value| !value.trim_start().starts_with("data:"))
            .map(str::len)
            .sum();
        let said = node
            .text()
            .filter(|_| node.is_text())
            .map_or(0, |said| said.chars().count());
        let is_drawn = node
            .parent()
            .is_some_and(|parent| DRAWS_TEXT.contains(&parent.tag_name().name()));
        let size = (written / BYTES_IN_A_PART + said / 8) as u64;
        Weight {
            elements: u64::from(node.is_element()),
            points: POINTS_OF_A_SHAPE + written as u64 / 2,
            parts: 1 + size,
            letters: if is_drawn { said as u64 } else { 0 },
            texts: u64::from(node.tag_name().name() == "text"),
            depth: 1,
        }
    }

    fn referred_by(&self, node: Node<'a, 'input>) -> Vec<&'a str> {
        let tag = node.tag_name().name();
        if !node.is_element() || tag == "stop" {
            return Vec::new();
        }
        let classes = node.attribute("class").unwrap_or_default();
        let chosen = classes.split_whitespace().map(Chosen::Class);
        let chosen = chosen.chain(node.attribute("id").map(Chosen::Id));
        let of_the_styles = chosen
            .chain([Chosen::Tag(tag), Chosen::Any])
            .flat_map(|chosen| self.styles.of(chosen));
        let written = node.attributes();
        written
            .flat_map(|attribute| references(attribute.value()))
            .chain(of_the_styles)
            .collect()
    }
}

fn without_comments(sheet: &str) -> String {
    let mut pieces = sheet.split("/*");
    let first = pieces.next().unwrap_or_default().to_owned();
    pieces.fold(first, |kept, piece| {
        kept + piece.split_once("*/").map_or("", |(_, after)| after)
    })
}

pub(super) fn are_few(document: &Document) -> bool {
    let sheets = document
        .descendants()
        .filter(|node| node.tag_name().name() == "style")
        .flat_map(|style| style.children())
        .filter_map(|inside| inside.text());
    let sheets: Vec<[String; 2]> = sheets
        .map(|sheet| [without_comments(sheet), sheet.to_owned()])
        .collect();
    let mut styles = Styles::default();
    for sheet in sheets.iter().flatten() {
        styles.read(sheet);
    }
    let mut named: HashMap<&str, Vec<Node>> = HashMap::new();
    for node in document.descendants() {
        if let Some(id) = node.attribute("id") {
            named.entry(id).or_default().push(node);
        }
    }
    let mut scale = Scale {
        named,
        styles,
        known: HashMap::new(),
        known_by_name: HashMap::new(),
    };
    let Some(whole) = scale.weigh(document.root_element(), 0) else {
        return false;
    };
    whole.elements.saturating_mul(scale.styles.rules) <= MOST_STYLE_CHECKS
}

pub(super) fn grows_by_its_entities(text: &str) -> bool {
    let starts = text.match_indices("<!ENTITY").map(|(at, _)| &text[at..]);
    let values = starts.filter_map(|entity| {
        let quote = entity.find(['"', '\''])?;
        entity[quote + 1..].split(&entity[quote..=quote]).next()
    });
    let mut longest = 0;
    for value in values {
        if names_entities(value) > 0 {
            return true;
        }
        longest = longest.max(value.len());
    }
    longest > 0 && names_entities(text).saturating_mul(longest) > MOST_BYTES_OF_ENTITIES
}

fn names_entities(text: &str) -> usize {
    let usual = ["#", "amp;", "lt;", "gt;", "quot;", "apos;"];
    let named = text.split('&').skip(1);
    named
        .filter(|rest| !usual.iter().any(|usual| rest.starts_with(usual)))
        .count()
}
