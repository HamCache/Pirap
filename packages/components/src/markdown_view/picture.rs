use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use gpui_kit::base::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin};
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, SharedString, Window, div, px};
use markdown::mdast::{Link, LinkReference, Node, Paragraph};
use pirap_icons::Icon;
use pirap_text::Msg;
use pirap_themes::tokens;

use crate::{Press, words};

const WIDEST: f32 = 420.;
const WIDEST_IN_A_LINE: f32 = 240.;

pub(super) type OnLink = Arc<dyn Fn(&str, &mut Window, &mut App) + Send + Sync>;

pub(super) fn is_opened(address: &str) -> bool {
    let is_mail = address
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"));
    is_mail || host(address).is_some()
}

fn host(address: &str) -> Option<&str> {
    let (scheme, rest) = address.split_once("://")?;
    let is_web = scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http");
    let place = rest.split(['/', '?', '#', '\\']).next()?;
    let place = place.rsplit_once('@').map_or(place, |(_, place)| place);
    (is_web && !place.is_empty()).then_some(place)
}

fn is_data(address: &str) -> bool {
    address
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"))
}

fn source_of(address: &str) -> Option<&str> {
    if is_data(address) {
        Some("data")
    } else {
        host(address)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Picture {
    about: String,
    address: String,
    page: Option<String>,
}

#[derive(Default)]
struct Read {
    source: String,
    urls: HashMap<String, String>,
}

#[derive(Clone, Default)]
pub(super) struct Definitions(Arc<Mutex<Read>>);

impl Definitions {
    fn url_of(&self, source: &str, name: &str) -> Option<String> {
        let mut read = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if read.source != source {
            read.urls = urls_by_name(source);
            source.clone_into(&mut read.source);
        }
        read.urls.get(name).cloned()
    }
}

fn urls_by_name(source: &str) -> HashMap<String, String> {
    fn gather(node: &Node, urls: &mut HashMap<String, String>) {
        if let Node::Definition(one) = node {
            urls.entry(one.identifier.clone())
                .or_insert_with(|| one.url.clone());
        }
        for child in node.children().into_iter().flatten() {
            gather(child, urls);
        }
    }
    let mut urls = HashMap::new();
    if let Ok(tree) = markdown::to_mdast(source, &markdown::ParseOptions::gfm()) {
        gather(&tree, &mut urls);
    }
    urls
}

fn picture(node: &Node, url_of: &dyn Fn(&str) -> Option<String>) -> Option<Picture> {
    match node {
        Node::Image(image) => Some(Picture {
            about: image.alt.clone(),
            address: image.url.clone(),
            page: None,
        }),
        Node::ImageReference(image) => Some(Picture {
            about: image.alt.clone(),
            address: url_of(&image.identifier).unwrap_or_default(),
            page: None,
        }),
        _ => None,
    }
}

fn linked_picture(node: &Node, url_of: &dyn Fn(&str) -> Option<String>) -> Option<Picture> {
    let (Node::Link(Link { children, .. }) | Node::LinkReference(LinkReference { children, .. })) =
        node
    else {
        return None;
    };
    let [only] = children.as_slice() else {
        return None;
    };
    let picture = picture(only, url_of)?;
    let page = match node {
        Node::Link(link) => link.url.clone(),
        Node::LinkReference(link) => url_of(&link.identifier)?,
        _ => return None,
    };
    is_opened(&page).then_some(Picture {
        page: Some(page),
        ..picture
    })
}

fn node_of(name: &str, picture: Picture) -> MarkdownNode {
    let about = SharedString::from(picture.about.clone());
    MarkdownNode::new(name.to_owned(), picture)
        .text(about.clone())
        .accessibility_label(about)
}

fn place_of(node: &MarkdownNode) -> usize {
    node.source_range().map_or(0, |range| range.start)
}

pub(super) struct PictureBlock(pub(super) OnLink, pub(super) Definitions);

impl MarkdownPlugin for PictureBlock {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "picture"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Paragraph(Paragraph { children, .. }) = node else {
            return None;
        };
        let [only] = children.as_slice() else {
            return None;
        };
        let url_of = |name: &str| self.1.url_of(cx.source(), name);
        Some(node_of(self.name(), picture(only, &url_of)?))
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = tokens(cx);
        let shown = node.data::<Picture>().cloned();
        let id = SharedString::from(format!("picture-{}", place_of(node)));
        let frame = div()
            .id(id.clone())
            .flex()
            .gap(px(10.))
            .items_start()
            .w_full()
            .max_w(px(WIDEST))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(9.))
            .border_1()
            .border_dashed()
            .border_color(tokens.muted)
            .bg(tokens.sunk)
            .child(Icon::Picture.sized(22.).text_color(tokens.muted));
        let Some(Picture { about, address, .. }) = shown else {
            return frame;
        };
        let note = |message: Msg| {
            words(message.text(cx))
                .text_size(px(12.))
                .text_color(tokens.muted)
        };
        let lines = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(2.))
            .flex_1()
            .min_w_0()
            .when(!about.is_empty(), |lines| {
                lines.child(words(about.clone()).font_weight(FontWeight::BOLD))
            });
        let open = host(&address).map(|_| self.open(&id, &about, &address, cx));
        let lines = match source_of(&address) {
            Some(source) => lines
                .child(note(Msg::PictureFrom {
                    host: source.to_owned(),
                }))
                .child(note(Msg::PictureNotLoaded))
                .children(open),
            None => lines.child(note(Msg::PictureHere { address })),
        };
        frame.child(lines)
    }
}

impl PictureBlock {
    fn open(&self, id: &SharedString, about: &str, address: &str, cx: &App) -> Press {
        let label = Msg::PictureOpen.text(cx);
        let spoken = Msg::PictureOpenOf {
            about: about.to_owned(),
        };
        let (on_link, address) = (self.0.clone(), address.to_owned());
        Press::new(SharedString::from(format!("{id}-open")), spoken.text(cx))
            .role(gpui_kit::Role::Link)
            .radius(4.)
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tokens(cx).accent)
            .on_click(move |_, window, cx| on_link(&address, window, cx))
            .child(words(label))
    }
}

pub(super) struct PictureInALine(pub(super) OnLink, pub(super) Definitions);

impl MarkdownPlugin for PictureInALine {
    fn name(&self) -> &'static str {
        "picture-in-a-line"
    }

    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let url_of = |name: &str| self.1.url_of(cx.source(), name);
        let picture = linked_picture(node, &url_of).or_else(|| picture(node, &url_of))?;
        Some(node_of(self.name(), picture))
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(Picture {
            about,
            address,
            page,
        }) = node.data::<Picture>().cloned()
        else {
            return div().into_any_element();
        };
        let tokens = tokens(cx);
        let icon = Icon::Picture.sized(13.).text_color(tokens.muted);
        let name = (!about.is_empty()).then(|| words(about.clone()).truncate());
        let is_on_the_web = host(&address).is_some();
        let place = words(source_of(&address).unwrap_or(&address).to_owned())
            .truncate()
            .text_size(px(12.))
            .text_color(tokens.muted);
        let frame = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .max_w(px(WIDEST_IN_A_LINE))
            .px(px(5.))
            .rounded(px(5.))
            .border_1()
            .border_dashed()
            .border_color(tokens.muted)
            .bg(tokens.sunk);
        let id = |part: &str| SharedString::from(format!("picture-{}-{part}", place_of(node)));
        let picture_label = Msg::PictureOpenOf {
            about: about.clone(),
        };
        let Some(page) = page else {
            let frame = frame.child(icon).children(name).child(place);
            if !is_on_the_web {
                return frame.into_any_element();
            }
            return self
                .link(id("open"), picture_label.text(cx), address)
                .child(frame)
                .into_any_element();
        };
        let page_label = if about.is_empty() {
            page.clone()
        } else {
            about.clone()
        };
        let to_the_page = self
            .link(id("page"), page_label.into(), page)
            .min_w_0()
            .gap(px(4.))
            .child(icon)
            .children(name);
        let frame = frame.child(to_the_page);
        if !is_on_the_web {
            return frame.child(place).into_any_element();
        }
        frame
            .child(
                self.link(id("open"), picture_label.text(cx), address)
                    .min_w_0()
                    .child(place),
            )
            .into_any_element()
    }
}

impl PictureInALine {
    fn link(&self, id: SharedString, label: SharedString, address: String) -> Press {
        let on_link = self.0.clone();
        Press::new(id, label)
            .role(gpui_kit::Role::Link)
            .radius(5.)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                on_link(&address, window, cx);
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_address_has_a_host() {
        for (address, wanted) in [
            ("https://a.test/b.png", Some("a.test")),
            ("HTTP://a.test:81?x", Some("a.test:81")),
            ("https://trusted.test@evil.test/x", Some("evil.test")),
            ("https://", None),
            ("file:///etc/passwd", None),
            ("javascript:alert(1)", None),
            ("images/a.png", None),
            ("//a.test/b.png", None),
        ] {
            assert_eq!(host(address), wanted, "{address}");
        }
    }

    fn names_looked_up(source: &str) -> usize {
        let count = std::cell::Cell::new(0);
        let url_of = |_: &str| {
            count.set(count.get() + 1);
            Some("https://a.test".to_owned())
        };
        let tree = markdown::to_mdast(source, &markdown::ParseOptions::gfm());
        let tree = tree.expect("it reads as Markdown");
        let paragraph = &tree.children().expect("a page has paragraphs")[0];
        for node in paragraph.children().expect("a paragraph has parts") {
            linked_picture(node, &url_of);
        }
        count.get()
    }

    #[test]
    fn a_link_of_words_by_name_does_not_look_its_name_up() {
        let end = "\n\n[shop]: https://a.test\n";
        assert_eq!(names_looked_up(&format!("[a][shop] [b][shop]{end}")), 0);
        assert_eq!(names_looked_up(&format!("[![a](b.png)][shop]{end}")), 1);
    }
}
