mod common;

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::pin::Pin;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::base::test_support::texts;
use gpui_kit::component::text::TextView;
use gpui_kit::http_client::http::HeaderValue;
use gpui_kit::http_client::{AsyncBody, HttpClient, Request, Response, Url};
use gpui_kit::prelude::*;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Context, SharedString, TestAppContext, Window, div};
use pirap_components::MarkdownView;

use common::{Page, open};

struct Straight;

impl HttpClient for Straight {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> Pin<Box<dyn Future<Output = gpui_kit::Result<Response<AsyncBody>>> + Send>> {
        let uri = request.uri().clone();
        Box::pin(async move {
            let place = uri.authority().expect("a place to ask").to_string();
            let mut stream = TcpStream::connect(place)?;
            write!(stream, "GET {} HTTP/1.1\r\n\r\n", uri.path())?;
            Ok(Response::builder().status(404).body(AsyncBody::empty())?)
        })
    }
}

struct Server {
    place: String,
    asked: Receiver<String>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let place = listener.local_addr().expect("an address").to_string();
        let (tell, asked) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut text = String::new();
                if let Ok(mut stream) = stream {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.read_to_string(&mut text);
                }
                if tell.send(text).is_err() {
                    return;
                }
            }
        });
        Self { place, asked }
    }

    fn first_request(&self) -> String {
        let _ = TcpStream::connect(&self.place).and_then(|mut stream| write!(stream, "the end"));
        self.asked
            .recv_timeout(Duration::from_secs(10))
            .expect("the last request comes through")
    }
}

#[derive(Default)]
struct Heard(Arc<Mutex<Vec<String>>>);

struct Docs {
    text: SharedString,
    is_plain: bool,
    heard: Heard,
}

impl Render for Docs {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let heard = self.heard.0.clone();
        let page = div().size_full();
        if self.is_plain {
            return page.child(TextView::markdown("docs", self.text.clone()));
        }
        page.child(MarkdownView::new(
            "docs",
            "Docs",
            self.text.clone(),
            move |url, _, _| heard.lock().expect("no panic").push(url.to_owned()),
        ))
    }
}

fn page(cx: &mut TestAppContext, text: String, is_plain: bool) -> Page<'_, Docs> {
    cx.update(|cx| cx.set_http_client(Arc::new(Straight)));
    let mut page = open(cx, (600., 800.), move |_, _| Docs {
        text: text.into(),
        is_plain,
        heard: Heard::default(),
    });
    for _ in 0..3 {
        page.settle();
    }
    page
}

impl Page<'_, Docs> {
    fn shown(&mut self) -> Vec<String> {
        self.cx.update(|window, _| {
            let shown = texts(window);
            shown.iter().map(|text| text.text().to_owned()).collect()
        })
    }

    fn says(&mut self, words: &str) -> bool {
        self.shown().iter().any(|text| text.contains(words))
    }

    fn heard(&mut self) -> Vec<String> {
        let heard = self.view.read_with(self.cx, |docs, _| docs.heard.0.clone());
        let mut heard = heard.lock().expect("no panic");
        std::mem::take(&mut heard)
    }
}

fn every_kind_of_picture(place: &str) -> String {
    format!(
        "# Docs\n\n![Alone](http://{place}/alone.png)\n\n\
         A line with ![inside](http://{place}/inside.png) it.\n\n\
         ![By name][shop]\n\n[shop]: http://{place}/name.png\n\n\
         [![Linked](http://{place}/linked.png)](http://{place}/page)\n\n\
         - ![In a list](http://{place}/list.png)\n\n\
         | a |\n| - |\n| ![In a table](http://{place}/table.png) |\n\n\
         <img src=\"http://{place}/html.png\">\n\n\
         > ![Quoted](http://{place}/quote.png)\n"
    )
}

#[gpui_kit::test]
fn the_kit_alone_would_ask_the_server(cx: &mut TestAppContext) {
    let server = Server::start();
    page(cx, format!("![A](http://{}/a.png)", server.place), true);
    assert!(server.first_request().starts_with("GET /a.png"));
}

#[gpui_kit::test]
fn no_picture_is_asked_from_the_server(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut page = page(cx, every_kind_of_picture(&server.place), false);
    assert_eq!(server.first_request(), "the end", "nothing came before it");
    assert!(page.says("Alone"));
}

#[gpui_kit::test]
fn a_picture_is_a_frame_with_its_words_host_and_link(cx: &mut TestAppContext) {
    let text = "![The shop](https://pictures.test/shop.png)\n\n![A file](images/a.png)";
    let mut page = page(cx, text.to_owned(), false);
    let shown = page.shown();
    for words in [
        "The shop",
        "Picture from pictures.test",
        "Pirap does not load pictures from the internet",
        "Open in browser",
        "A file",
        "Picture at images/a.png. Pirap does not show it.",
    ] {
        assert!(shown.iter().any(|text| text == words), "{words}: {shown:?}");
    }
    assert!(!page.is_shown("picture-45-open"), "a file has no link");
    page.click("picture-0-open");
    assert_eq!(page.heard(), ["https://pictures.test/shop.png"]);
}

#[gpui_kit::test]
fn a_picture_in_a_line_names_its_host_and_opens(cx: &mut TestAppContext) {
    let text = "See ![Badge](https://pictures.test/b.png) here";
    let mut page = page(cx, text.to_owned(), false);
    assert!(page.says("Badge"));
    assert!(page.says("pictures.test"));
    page.click("picture-4-open");
    assert_eq!(page.heard(), ["https://pictures.test/b.png"]);
}

#[gpui_kit::test]
fn the_link_of_a_picture_is_reached_with_the_keyboard(cx: &mut TestAppContext) {
    let mut page = page(cx, "![A](https://a.test/a.png)".to_owned(), false);
    page.press("tab");
    for _ in 0..3 {
        let is_there = page.cx.update(|window, _| {
            let elements = window.elements();
            let mut focused = elements.iter().filter(|one| one.focused() == Some(true));
            focused.any(|one| one.label().is_some_and(|label| label.contains("Open")))
        });
        if is_there {
            break;
        }
        page.press("tab");
    }
    page.press("enter");
    assert_eq!(page.heard(), ["https://a.test/a.png"]);
}

#[gpui_kit::test]
fn only_web_and_mail_links_are_links(cx: &mut TestAppContext) {
    let mut page = page(
        cx,
        "[web](https://a.test)\n\n[mail](mailto:a@b.test)\n\n[file](file:///etc/passwd)\n\n[run](javascript:alert)"
            .to_owned(),
        false,
    );
    for words in ["web", "mail", "file", "run"] {
        page.click_words(words);
    }
    assert_eq!(page.heard(), ["https://a.test", "mailto:a@b.test"]);
}

impl Page<'_, Docs> {
    fn click_words(&mut self, words: &str) {
        let place = self.cx.update(|window, _| {
            let shown = texts(window);
            let found = shown.iter().find(|text| text.text() == words);
            found.map(|text| text.bounds())
        });
        let bounds = place.unwrap_or_else(|| panic!("{words} is shown"));
        let place = gpui_kit::point(bounds.left() + gpui_kit::px(4.), common::middle(bounds).y);
        self.cx
            .simulate_click(place, gpui_kit::Modifiers::default());
        self.settle();
    }
}
