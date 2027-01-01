use std::collections::HashMap;

use resvg::usvg::roxmltree::{Document, Node, NodeId};

const MOST_PARTS: u64 = 500_000;
const MOST_LETTERS: u64 = 20_000;
const MOST_TEXTS: u64 = 2_000;
const DEEPEST: u32 = 512;
const MOST_STYLE_CHECKS: u64 = 50_000_000;
const DRAWS_TEXT: [&str; 4] = ["text", "tspan", "textPath", "a"];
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

#[derive(Default)]
struct Styles<'a> {
    of_a_class: HashMap<&'a str, Vec<&'a str>>,
    of_any: Vec<&'a str>,
    rules: u64,
}

impl<'a> Styles<'a> {
    fn read(sheet: &'a str) -> Self {
        let mut styles = Self::default();
        for rule in sheet.split('}') {
            styles.rules += 1;
            let Some((selectors, body)) = rule.split_once('{') else {
                continue;
            };
            styles.rules += selectors.matches(',').count() as u64;
            let named: Vec<&str> = references(body).collect();
            if named.is_empty() {
                continue;
            }
            for selector in selectors.split(',') {
                match class_of(selector) {
                    Some(class) => styles.of_a_class.entry(class).or_default().extend(&named),
                    None => styles.of_any.extend(&named),
                }
            }
        }
        styles
    }
}

fn class_of(selector: &str) -> Option<&str> {
    let is_of_a_name = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '-';
    let (_, class) = selector.trim().split_once('.')?;
    (!class.is_empty() && class.chars().all(is_of_a_name)).then_some(class)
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
    named: HashMap<&'a str, Node<'a, 'input>>,
    styles: Styles<'a>,
    known: HashMap<NodeId, Weight>,
}

impl<'a, 'input> Scale<'a, 'input> {
    fn weigh(&mut self, node: Node<'a, 'input>, level: u32) -> Option<Weight> {
        if let Some(known) = self.known.get(&node.id()) {
            return Some(*known);
        }
        if level > DEEPEST {
            return None;
        }
        self.known.insert(node.id(), Weight::default());
        let mut weight = Self::alone(node);
        for child in node.children() {
            weight.hold(self.weigh(child, level + 1)?);
        }
        let linked = node
            .attributes()
            .filter(|attribute| attribute.name() == "href")
            .filter_map(|attribute| attribute.value().trim().strip_prefix('#'));
        for id in linked {
            if let Some(target) = self.named.get(id).copied() {
                weight.hold(self.weigh(target, level + 1)?);
            }
        }
        for id in self.referred_by(node) {
            let Some(target) = self.named.get(id).copied() else {
                continue;
            };
            let inner = self.weigh(target, level + 1)?;
            let times = match target.tag_name().name() {
                "marker" => weight.points,
                _ => weight.elements,
            };
            weight.hold(Weight {
                elements: 0,
                points: 0,
                parts: inner.parts.saturating_mul(times),
                letters: inner.letters.saturating_mul(times),
                texts: inner.texts.saturating_mul(times),
                depth: inner.depth,
            });
            if weight.is_too_much() {
                return None;
            }
        }
        self.known.insert(node.id(), weight);
        (!weight.is_too_much()).then_some(weight)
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
        if !node.is_element() {
            return Vec::new();
        }
        let classes = node.attribute("class").unwrap_or_default();
        let of_its_classes = classes
            .split_whitespace()
            .filter_map(|class| self.styles.of_a_class.get(class))
            .flatten();
        node.attributes()
            .flat_map(|attribute| references(attribute.value()))
            .chain(of_its_classes.copied())
            .chain(self.styles.of_any.iter().copied())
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
    let sheet: String = document
        .descendants()
        .filter(|node| node.tag_name().name() == "style")
        .flat_map(|style| style.children())
        .filter_map(|inside| inside.text())
        .collect();
    let sheet = without_comments(&sheet);
    let named = document
        .descendants()
        .filter_map(|node| Some((node.attribute("id")?, node)))
        .collect();
    let mut scale = Scale {
        named,
        styles: Styles::read(&sheet),
        known: HashMap::new(),
    };
    let Some(whole) = scale.weigh(document.root_element(), 0) else {
        return false;
    };
    whole.elements.saturating_mul(scale.styles.rules) <= MOST_STYLE_CHECKS
}
