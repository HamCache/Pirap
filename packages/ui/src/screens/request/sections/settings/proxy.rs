use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Window, div, px};
use pirap_application::session::FieldState;
use pirap_components::{Choice, Dropdown, KnownNames};
use pirap_domain::request::{ProxyChoice, ProxyServer, RequestSettings};
use pirap_domain::template::is_only_a_placeholder;
use pirap_domain::{SecretSlot, SecretValue};
use pirap_text::Msg;

use super::super::Shown;
use super::alter;
use super::rows::{Line, Note, Restore, reset_slot};
use super::typed::TypedBox;
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::Secrets;
use crate::screens::request::model::{Page, RequestChange};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Inherit,
    System,
    Off,
    Custom,
}

fn way_of(proxy: &ProxyChoice) -> Way {
    match proxy {
        ProxyChoice::Inherit => Way::Inherit,
        ProxyChoice::System => Way::System,
        ProxyChoice::Off => Way::Off,
        ProxyChoice::Custom(_) => Way::Custom,
    }
}

pub(in crate::screens::request) struct ProxyFields {
    pub(super) url: TypedBox,
    pub(super) left_behind: Option<ProxyServer>,
    bypass: TypedBox,
    username: TypedBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::screens::request) enum ProxyOf {
    ARequest,
    AFolder,
    ACollection,
}

fn server_of(settings: &RequestSettings) -> Option<&ProxyServer> {
    match &settings.proxy {
        ProxyChoice::Custom(server) => Some(server),
        ProxyChoice::Inherit | ProxyChoice::System | ProxyChoice::Off => None,
    }
}

fn server_mut(settings: &mut RequestSettings) -> Option<&mut ProxyServer> {
    match &mut settings.proxy {
        ProxyChoice::Custom(server) => Some(server),
        ProxyChoice::Inherit | ProxyChoice::System | ProxyChoice::Off => None,
    }
}

fn is_a_port(port: &str) -> bool {
    port.parse::<u16>().is_ok_and(|port| port > 0)
}

fn is_a_proxy_address(url: &str) -> bool {
    if url.contains("{{") {
        return true;
    }
    let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
    let scheme = scheme.to_ascii_lowercase();
    let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = match place.rsplit_once(':') {
        Some((host, port)) if !port.ends_with(']') => (host, Some(port)),
        Some(_) | None => (place, None),
    };
    ["http", "https", "socks5", "socks5h", "socks"].contains(&scheme.as_str())
        && !host.is_empty()
        && !url.contains(char::is_whitespace)
        && port.is_none_or(is_a_port)
}

fn address(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    let Some(server) = server_mut(settings) else {
        return Ok(());
    };
    let url = typed.trim();
    if url.contains('@') {
        return Err(Msg::ConfigProxyLogin);
    }
    if !url.is_empty() && !is_a_proxy_address(url) {
        return Err(Msg::ConfigProxyWrong);
    }
    url.clone_into(&mut server.url);
    if url.is_empty() {
        return Err(Msg::ConfigProxyMissing);
    }
    Ok(())
}

fn left_out(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    let Some(server) = server_mut(settings) else {
        return Ok(());
    };
    let hosts = typed.split(',').map(str::trim);
    let hosts: Vec<&str> = hosts.filter(|host| !host.is_empty()).collect();
    let is_a_host = |host: &&str| {
        host.contains("{{") || !host.contains("://") && !host.contains(char::is_whitespace)
    };
    if !hosts.iter().all(is_a_host) {
        return Err(Msg::ConfigBypassWrong);
    }
    server.bypass = hosts.into_iter().map(str::to_owned).collect();
    Ok(())
}

fn named(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    if let Some(server) = server_mut(settings) {
        typed.clone_into(&mut server.username);
    }
    Ok(())
}

impl ProxyFields {
    pub fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            left_behind: None,
            url: TypedBox::new(
                "config-proxy-url",
                |settings| server_of(settings).map_or_else(String::new, |one| one.url.clone()),
                address,
                page,
                window,
                cx,
            )
            .taken_on_leave(),
            bypass: TypedBox::new(
                "config-proxy-bypass",
                |settings| {
                    server_of(settings).map_or_else(String::new, |one| one.bypass.join(", "))
                },
                left_out,
                page,
                window,
                cx,
            ),
            username: TypedBox::new(
                "config-proxy-username",
                |settings| server_of(settings).map_or_else(String::new, |one| one.username.clone()),
                named,
                page,
                window,
                cx,
            ),
        }
    }

    pub fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        for one in self.boxes() {
            one.follow(page, window, cx);
        }
    }

    pub fn revert(&mut self) {
        for one in self.boxes() {
            one.revert();
        }
    }

    pub(super) fn boxes(&mut self) -> [&mut TypedBox; 3] {
        [&mut self.url, &mut self.bypass, &mut self.username]
    }

    pub fn rows(
        &self,
        shown: &mut Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> Vec<AnyElement> {
        let page = shown.page;
        let settings = &page.request.settings;
        let Some(server) = server_of(settings) else {
            return Vec::new();
        };
        let typed = |one: &TypedBox,
                     name: Msg,
                     about: Msg,
                     restore: Restore,
                     cx: &mut Context<RequestScreen>| {
            let wrong = one.wrong(page, cx);
            let field = one
                .field(name.clone(), shown.names, cx)
                .wrong(wrong.is_some());
            let line = Line {
                id: one.id,
                name,
                note: Note::unless_wrong(about, wrong),
                restore,
            };
            let control = div().flex_1().min_w_0().child(field);
            line.above(control, settings, cx)
        };
        vec![
            typed(
                &self.url,
                Msg::ConfigProxyUrl,
                Msg::ConfigProxyUrlAbout,
                |settings| {
                    if let Some(server) = server_mut(settings) {
                        server.url.clear();
                    }
                },
                cx,
            ),
            typed(
                &self.bypass,
                Msg::ConfigBypass,
                Msg::ConfigBypassAbout,
                |settings| {
                    if let Some(server) = server_mut(settings) {
                        server.bypass.clear();
                    }
                },
                cx,
            ),
            typed(
                &self.username,
                Msg::ConfigProxyUser,
                Msg::ConfigProxyUserAbout,
                |settings| {
                    if let Some(server) = server_mut(settings) {
                        server.username.clear();
                    }
                },
                cx,
            ),
            secret_row(
                Secret {
                    id: "config-proxy-password",
                    name: Msg::ConfigProxyPassword,
                    slot: SecretSlot::proxy_password(),
                    written: &server.password,
                },
                page,
                shown.names,
                shown.secrets,
                window,
                cx,
            ),
        ]
    }
}

pub(super) struct Secret<'a> {
    pub id: &'static str,
    pub name: Msg,
    pub slot: SecretSlot,
    pub written: &'a str,
}

pub(super) fn secret_row(
    secret: Secret<'_>,
    page: &Page,
    names: &KnownNames,
    secrets: &mut Secrets,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let Secret {
        id,
        name,
        slot,
        written,
    } = secret;
    let is_kept = page
        .secrets
        .iter()
        .any(|field| field.slot == slot && field.state != FieldState::Empty);
    let is_filled = is_kept || is_only_a_placeholder(written);
    let field = secrets.field(&name.text(cx), &slot, page, names, window, cx);
    let reset = reset_slot(id, &name, is_filled, cx, move |screen, window, cx| {
        screen.empty_secret(slot.clone(), window, cx);
    });
    let line = Line {
        id,
        name,
        note: Note::About(Msg::ConfigSecretAbout),
        restore: |_| {},
    };
    line.above_with(field, reset, is_filled, cx)
}

impl RequestScreen {
    fn empty_secret(&mut self, slot: SecretSlot, window: &mut Window, cx: &mut Context<Self>) {
        self.close_secrets(window, cx);
        let value = SecretValue::new(String::new());
        self.change(RequestChange::Secret { slot, value }, cx);
    }

    pub(super) fn proxy_fields(&mut self) -> Option<&mut ProxyFields> {
        let editor = self.editor.as_mut()?;
        let settings = editor.sections.settings.as_mut();
        settings
            .map(|tab| &mut tab.proxy)
            .or_else(|| editor.group.proxy_fields())
    }

    fn choose_proxy(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        let current = page.request.settings.proxy.clone();
        if way_of(&current) == way {
            return;
        }
        let Some(fields) = self.proxy_fields() else {
            return;
        };
        if let ProxyChoice::Custom(server) = &current {
            fields.left_behind = Some(server.clone());
        }
        let next = match way {
            Way::Inherit => ProxyChoice::Inherit,
            Way::System => ProxyChoice::System,
            Way::Off => ProxyChoice::Off,
            Way::Custom => ProxyChoice::Custom(fields.left_behind.clone().unwrap_or_default()),
        };
        self.close_secrets(window, cx);
        alter(self, cx, |settings| settings.proxy = next);
    }
}

fn proxy_choices(of: ProxyOf, cx: &App) -> Vec<Choice<Way>> {
    let inherit = (
        Way::Inherit,
        Msg::ConfigProxyInherit,
        Msg::ConfigProxyInheritAbout,
    );
    let own = [
        (
            Way::System,
            Msg::ConfigProxySystem,
            Msg::ConfigProxySystemAbout,
        ),
        (Way::Off, Msg::ConfigProxyOff, Msg::ConfigProxyOffAbout),
        (
            Way::Custom,
            Msg::ConfigProxyCustom,
            Msg::ConfigProxyCustomAbout,
        ),
    ];
    let inherit = (of != ProxyOf::ACollection).then_some(inherit);
    inherit
        .into_iter()
        .chain(own)
        .map(|(way, title, about)| Choice::new(way, title.text(cx), about.text(cx)))
        .collect()
}

fn proxy_choice(
    settings: &RequestSettings,
    of: ProxyOf,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let shown = match (of, way_of(&settings.proxy)) {
        (ProxyOf::ACollection, Way::Inherit) => Way::System,
        (_, way) => way,
    };
    let screen = cx.entity();
    let dropdown = Dropdown::new(
        "config-proxy",
        Msg::ConfigProxy.text(cx),
        proxy_choices(of, cx),
        Some(&shown),
        move |way: &Way, window, cx| {
            let way = match (of, *way) {
                (ProxyOf::ACollection, Way::System) => Way::Inherit,
                (_, way) => way,
            };
            screen.update(cx, |screen, cx| screen.choose_proxy(way, window, cx));
        },
    );
    div().w(px(180.)).child(dropdown).into_any_element()
}

pub(in crate::screens::request) fn proxy_row(
    settings: &RequestSettings,
    of: ProxyOf,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let choice = proxy_choice(settings, of, cx);
    let about = match of {
        ProxyOf::ARequest => Msg::ConfigProxyAbout,
        ProxyOf::AFolder => Msg::GroupProxyAboutOfAFolder,
        ProxyOf::ACollection => Msg::GroupProxyAbout,
    };
    let line = Line {
        id: "config-proxy",
        name: Msg::ConfigProxy,
        note: Note::About(about),
        restore: |settings| settings.proxy = ProxyChoice::Inherit,
    };
    line.beside(choice, settings, cx)
}
