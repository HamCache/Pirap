use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use granit_parser::{ErrorKind, Event, Marker, Options, Parser, ScalarStyle, ScanError};
use pirap_domain::env_file::{BrokenReason, ImportError, WarningReason};

use super::DEEPEST_NESTING;
use super::collect::Collector;

const MOST_NODES_FROM_ALIASES: usize = 100_000;

pub(super) struct Node {
    pub(super) at: Place,
    pub(super) body: Body,
    nodes: usize,
    depth: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Place {
    pub(super) line: usize,
    column: usize,
}

pub(super) enum Body {
    Null,
    Text(String),
    List(Vec<Rc<Node>>),
    Map(Vec<(Rc<Node>, Rc<Node>)>),
}

pub(super) struct YamlFile {
    pub(super) root: Option<Rc<Node>>,
    pub(super) other_document: Option<Place>,
}

pub(super) struct Entry<'a> {
    pub(super) name: &'a str,
    pub(super) line: usize,
    pub(super) value: &'a Rc<Node>,
}

pub(super) fn read_flat(text: &str) -> Result<Collector, ImportError> {
    let file = parse(text)?;
    let mut collected = Collector::default();
    if let Some(place) = file.other_document {
        collected.warn(place.line, None, WarningReason::OtherDocumentSkipped);
    }
    let Some(root) = &file.root else {
        return Ok(collected);
    };
    for entry in root.entries()? {
        match &entry.value.body {
            Body::Text(value) => collected.add(entry.name, value.as_str(), entry.line, None),
            Body::Null => collected.add(
                entry.name,
                "",
                entry.line,
                Some(WarningReason::NullReadAsEmpty),
            ),
            Body::List(_) | Body::Map(_) => {
                collected.skip(entry.name, entry.line, WarningReason::NestedValueSkipped);
            }
        }
    }
    Ok(collected)
}

impl Place {
    pub(super) fn of(marker: Marker) -> Self {
        Self {
            line: marker.line().max(1),
            column: marker.col() + 1,
        }
    }

    pub(super) fn broken(self, reason: BrokenReason) -> ImportError {
        ImportError::Broken {
            line: self.line,
            column: self.column,
            reason,
        }
    }
}

impl Node {
    fn new(at: Place, body: Body) -> Self {
        let (nodes, depth) = match &body {
            Body::Null | Body::Text(_) => (0, 0),
            Body::List(items) => size(items.iter()),
            Body::Map(entries) => size(entries.iter().flat_map(|(name, value)| [name, value])),
        };
        Self {
            at,
            body,
            nodes: nodes.saturating_add(1),
            depth: depth + 1,
        }
    }

    fn is_null(&self) -> bool {
        matches!(self.body, Body::Null)
    }

    pub(super) fn broken(&self, reason: BrokenReason) -> ImportError {
        self.at.broken(reason)
    }

    pub(super) fn entries(&self) -> Result<Vec<Entry<'_>>, ImportError> {
        let mut entries = Vec::new();
        self.collect_entries(&mut entries, &mut HashSet::new())?;
        Ok(entries)
    }

    fn collect_entries<'a>(
        &'a self,
        entries: &mut Vec<Entry<'a>>,
        from_nearer_maps: &mut HashSet<&'a str>,
    ) -> Result<(), ImportError> {
        let Body::Map(map) = &self.body else {
            return Err(self.broken(BrokenReason::NotNamesAndValues));
        };
        let mut merged = Vec::new();
        let mut own_names = Vec::new();
        for (name, value) in map {
            let text = match &name.body {
                Body::Text(text) => text.as_str(),
                Body::Null => "",
                Body::List(_) | Body::Map(_) => {
                    return Err(name.broken(BrokenReason::NotNamesAndValues));
                }
            };
            if text == "<<" {
                match &value.body {
                    Body::List(maps) => merged.extend(maps),
                    Body::Null | Body::Text(_) | Body::Map(_) => merged.push(value),
                }
            } else if !from_nearer_maps.contains(text) {
                own_names.push(text);
                entries.push(Entry {
                    name: text,
                    line: name.at.line,
                    value,
                });
            }
        }
        from_nearer_maps.extend(own_names);
        for map in merged {
            map.collect_entries(entries, from_nearer_maps)?;
        }
        Ok(())
    }
}

fn size<'a>(children: impl Iterator<Item = &'a Rc<Node>>) -> (usize, usize) {
    children.fold((0, 0), |(nodes, depth), child| {
        (nodes.saturating_add(child.nodes), depth.max(child.depth))
    })
}

struct OpenCollection {
    at: Place,
    anchor: usize,
    is_map: bool,
    children: Vec<Rc<Node>>,
}

impl OpenCollection {
    fn close(self) -> Node {
        let mut children = self.children.into_iter();
        let body = if self.is_map {
            Body::Map(std::iter::from_fn(|| children.next().zip(children.next())).collect())
        } else {
            Body::List(children.collect())
        };
        Node::new(self.at, body)
    }
}

pub(super) fn parse(text: &str) -> Result<YamlFile, ImportError> {
    let mut options = Options::default();
    options.flow_nesting_limit = DEEPEST_NESTING;
    options.block_nesting_limit = DEEPEST_NESTING;
    options.set_emit_comments(false);

    let mut open: Vec<OpenCollection> = Vec::new();
    let mut anchors: HashMap<usize, Rc<Node>> = HashMap::new();
    let mut nodes_from_aliases = 0_usize;
    let mut root: Option<Rc<Node>> = None;
    for event in Parser::new_from_str_with_options(text, options) {
        let (event, span) = event.map_err(|error| broken(&error))?;
        let at = Place::of(span.start);
        let (anchor, node) = match event {
            Event::Scalar {
                value,
                style,
                anchor_id,
                ..
            } => {
                let is_plain = matches!(style, ScalarStyle::Plain { .. });
                let is_null = is_plain && matches!(&*value, "" | "~" | "null" | "Null" | "NULL");
                let body = if is_null {
                    Body::Null
                } else {
                    Body::Text(value.into_owned())
                };
                (anchor_id, Rc::new(Node::new(at, body)))
            }
            Event::Alias { anchor_id, .. } => {
                let node = anchors
                    .get(&anchor_id)
                    .ok_or_else(|| at.broken(BrokenReason::Syntax))?;
                nodes_from_aliases = nodes_from_aliases.saturating_add(node.nodes);
                if nodes_from_aliases > MOST_NODES_FROM_ALIASES {
                    return Err(at.broken(BrokenReason::TooManyAliases));
                }
                (0, Rc::clone(node))
            }
            Event::SequenceStart { anchor_id, .. } | Event::MappingStart { anchor_id, .. } => {
                open.push(OpenCollection {
                    at,
                    anchor: anchor_id,
                    is_map: matches!(event, Event::MappingStart { .. }),
                    children: Vec::new(),
                });
                continue;
            }
            Event::SequenceEnd { .. } | Event::MappingEnd { .. } => {
                let Some(collection) = open.pop() else {
                    return Err(at.broken(BrokenReason::Syntax));
                };
                (collection.anchor, Rc::new(collection.close()))
            }
            Event::DocumentStart { .. } if root.as_ref().is_some_and(|root| !root.is_null()) => {
                return Ok(YamlFile {
                    root,
                    other_document: Some(at),
                });
            }
            _ => continue,
        };
        if node.depth > DEEPEST_NESTING {
            return Err(node.broken(BrokenReason::TooDeep));
        }
        if anchor != 0 {
            anchors.insert(anchor, Rc::clone(&node));
        }
        match open.last_mut() {
            Some(collection) => collection.children.push(node),
            None => root = Some(node),
        }
    }
    let root = root.filter(|root| !root.is_null());
    Ok(YamlFile {
        root,
        other_document: None,
    })
}

fn broken(error: &ScanError) -> ImportError {
    let reason = match error.kind() {
        ErrorKind::UnclosedQuotedScalar => BrokenReason::UnclosedQuote,
        ErrorKind::RecursionLimitExceeded => BrokenReason::TooDeep,
        ErrorKind::UnexpectedEof
        | ErrorKind::UnexpectedEofBlockMapping
        | ErrorKind::UnexpectedEofBlockSequence
        | ErrorKind::UnexpectedEofFlowMapping
        | ErrorKind::UnexpectedEofFlowSequence
        | ErrorKind::UnexpectedEofImplicitFlowMapping
        | ErrorKind::UnclosedFlowCollection { .. } => BrokenReason::UnexpectedEnd,
        _ => BrokenReason::Syntax,
    };
    Place::of(*error.marker()).broken(reason)
}
