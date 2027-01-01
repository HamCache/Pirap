use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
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

pub(super) struct ProxyFields {
    pub(super) url: TypedBox,
    bypass: TypedBox,
    username: TypedBox,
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

    pub fn boxes(&mut self) -> [&mut TypedBox; 3] {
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

    fn choose_proxy(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        let current = page.request.settings.proxy.clone();
        if way_of(&current) == way {
            return;
        }
        let Some(tab) = self.settings_tab() else {
            return;
        };
        if let ProxyChoice::Custom(server) = &current {
            tab.left_behind_proxy = Some(server.clone());
        }
        let next = match way {
            Way::Inherit => ProxyChoice::Inherit,
            Way::System => ProxyChoice::System,
            Way::Off => ProxyChoice::Off,
            Way::Custom => ProxyChoice::Custom(tab.left_behind_proxy.clone().unwrap_or_default()),
        };
        self.close_secrets(window, cx);
        alter(self, cx, |settings| settings.proxy = next);
    }
}

pub(super) fn proxy_choice(
    settings: &RequestSettings,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let choice = |value, title: Msg, about: Msg| Choice::new(value, title.text(cx), about.text(cx));
    let choices = vec![
        choice(
            Way::Inherit,
            Msg::ConfigProxyInherit,
            Msg::ConfigProxyInheritAbout,
        ),
        choice(
            Way::System,
            Msg::ConfigProxySystem,
            Msg::ConfigProxySystemAbout,
        ),
        choice(Way::Off, Msg::ConfigProxyOff, Msg::ConfigProxyOffAbout),
        choice(
            Way::Custom,
            Msg::ConfigProxyCustom,
            Msg::ConfigProxyCustomAbout,
        ),
    ];
    let screen = cx.entity();
    let dropdown = Dropdown::new(
        "config-proxy",
        Msg::ConfigProxy.text(cx),
        choices,
        Some(&way_of(&settings.proxy)),
        move |way: &Way, window, cx| {
            let way = *way;
            screen.update(cx, |screen, cx| screen.choose_proxy(way, window, cx));
        },
    );
    div().w(px(180.)).child(dropdown).into_any_element()
}
