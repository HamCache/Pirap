mod groups;
mod keys;
mod proxy;
mod rows;
mod tls;
mod typed;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Window};
use pirap_application::session::{EditPlace, FieldState};
use pirap_components::{Button, Mark};
use pirap_domain::request::{ClientCertificate, RequestSettings};
use pirap_domain::{SecretSlot, SecretValue};
use pirap_text::Msg;

use self::groups::parsing;
pub(in crate::screens::request) use self::keys::Followed;
pub(in crate::screens::request) use self::proxy::{ProxyFields, ProxyOf, proxy_row};
pub(super) use self::rows::toggle;
pub(in crate::screens::request) use self::rows::{Note, noted_row, plain_row};
use self::tls::ciphers_box;
use self::typed::TypedBox;
use super::{Shown, Tab, dot_when};
use crate::screens::request::RequestScreen;
use crate::screens::request::inputs::head;
use crate::screens::request::model::{Page, RequestChange, RequestCommand};

pub(super) struct Settings {
    timeout: TypedBox,
    most_redirects: TypedBox,
    proxy: ProxyFields,
    ciphers: TypedBox,
    left_behind_certificates: Vec<ClientCertificate>,
    followed: Followed,
}

fn altered(
    screen: &RequestScreen,
    change: impl FnOnce(&mut RequestSettings),
) -> Option<RequestChange> {
    let current = &screen.model.page.as_ref()?.request.settings;
    let mut next = current.clone();
    change(&mut next);
    (next != *current).then(|| RequestChange::Settings(Box::new(next)))
}

fn alter(
    screen: &RequestScreen,
    cx: &mut Context<RequestScreen>,
    change: impl FnOnce(&mut RequestSettings),
) {
    if let Some(change) = altered(screen, change) {
        screen.change(change, cx);
    }
}

fn whole_milliseconds(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    let typed = typed.trim();
    settings.timeout_ms = if typed.is_empty() {
        RequestSettings::default().timeout_ms
    } else {
        typed.parse().map_err(|_| Msg::ConfigWrongTimeout)?
    };
    Ok(())
}

fn whole_count(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    let typed = typed.trim();
    settings.most_redirects = if typed.is_empty() {
        RequestSettings::default().most_redirects
    } else {
        typed.parse().map_err(|_| Msg::ConfigWrongCount)?
    };
    Ok(())
}

impl Tab for Settings {
    fn mark(page: &Page) -> Mark {
        dot_when(!is_untouched(&page.request.settings))
    }

    fn new(page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) -> Self {
        Self {
            timeout: TypedBox::new(
                "config-timeout",
                |settings| settings.timeout_ms.to_string(),
                whole_milliseconds,
                page,
                window,
                cx,
            ),
            most_redirects: TypedBox::new(
                "config-most-redirects",
                |settings| settings.most_redirects.to_string(),
                whole_count,
                page,
                window,
                cx,
            ),
            proxy: ProxyFields::new(page, window, cx),
            ciphers: ciphers_box(page, window, cx),
            left_behind_certificates: Vec::new(),
            followed: Followed::default(),
        }
    }

    fn follow(&mut self, page: &Page, window: &mut Window, cx: &mut Context<RequestScreen>) {
        for one in self.boxes() {
            one.follow(page, window, cx);
        }
    }

    fn revert(&mut self) {
        for one in self.boxes() {
            one.revert();
        }
    }

    fn draw(
        &mut self,
        mut shown: Shown<'_>,
        window: &mut Window,
        cx: &mut Context<RequestScreen>,
    ) -> AnyElement {
        let page = shown.page;
        let mut rows = vec![connection_head(page, cx)];
        rows.extend(self.connection(&mut shown, window, cx));
        rows.push(section(Msg::ConfigRedirects, cx));
        rows.extend(self.redirects(page, shown.names, cx));
        rows.push(section(Msg::ConfigParsing, cx));
        rows.extend(parsing(&page.request.settings, cx));
        rows.push(section(Msg::ConfigTls, cx));
        rows.extend(self.tls(&mut shown, window, cx));
        self.followed.around(rows, window, cx).into_any_element()
    }
}

fn section(title: Msg, cx: &mut Context<RequestScreen>) -> AnyElement {
    head(title.text(cx), []).into_any_element()
}

fn connection_head(page: &Page, cx: &mut Context<RequestScreen>) -> AnyElement {
    let reset = Button::new("reset-settings", Msg::ConfigReset.text(cx))
        .disabled(is_untouched(&page.request.settings))
        .on_click(cx.listener(|screen, _, window, cx| screen.reset_settings(window, cx)));
    head(Msg::ConfigConnection.text(cx), [reset.into_any_element()]).into_any_element()
}

fn is_untouched(settings: &RequestSettings) -> bool {
    let first = RequestSettings {
        run_scripts: settings.run_scripts,
        server_cipher_order: settings.server_cipher_order,
        extra: settings.extra.clone(),
        ..RequestSettings::default()
    };
    *settings == first
}

impl Settings {
    fn boxes(&mut self) -> impl Iterator<Item = &mut TypedBox> {
        let own = [
            &mut self.timeout,
            &mut self.most_redirects,
            &mut self.ciphers,
        ];
        own.into_iter().chain(self.proxy.boxes())
    }
}

impl RequestScreen {
    pub(in crate::screens::request) fn commit_typed(&self, cx: &mut Context<Self>) {
        if let Some((place, change)) = self.typed_and_not_left(cx) {
            self.send(RequestCommand::Edit { place, change }, cx);
        }
    }

    pub(crate) fn typed_and_not_left(&self, cx: &App) -> Option<(EditPlace, RequestChange)> {
        let editor = self.editor.as_ref()?;
        let of_a_request = editor.sections.settings.as_ref().map(|tab| &tab.proxy);
        let proxy = of_a_request.or_else(|| editor.group.proxy_fields_shown())?;
        let place = self.model.page.as_ref()?.place.clone()?;
        Some((place, proxy.url.left(self, cx)?))
    }

    fn settings_tab(&mut self) -> Option<&mut Settings> {
        self.editor.as_mut()?.sections.settings.as_mut()
    }

    fn reset_setting(
        &mut self,
        id: &str,
        restore: rows::Restore,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.settings_tab() {
            for one in tab.boxes().filter(|one| one.id == id) {
                one.revert();
            }
        } else if let Some(fields) = self.proxy_fields() {
            let mut boxes = fields.boxes().into_iter();
            if let Some(one) = boxes.find(|one| one.id == id) {
                one.revert();
            }
        }
        self.close_secrets(window, cx);
        self.forget_left_behind(id == "config-proxy", id == "config-certificate", cx);
        alter(self, cx, restore);
        self.follow_settings(window, cx);
    }

    fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.settings_tab() {
            tab.revert();
        }
        self.close_secrets(window, cx);
        self.forget_left_behind(true, true, cx);
        alter(self, cx, |settings| {
            *settings = RequestSettings {
                run_scripts: settings.run_scripts,
                server_cipher_order: settings.server_cipher_order,
                extra: std::mem::take(&mut settings.extra),
                ..RequestSettings::default()
            };
        });
        self.follow_settings(window, cx);
    }

    fn forget_left_behind(&mut self, proxy: bool, certificate: bool, cx: &mut Context<Self>) {
        let mut left = Vec::new();
        if let Some(fields) = self.proxy_fields().filter(|_| proxy) {
            let server = fields.left_behind.take();
            left.extend(server.map(|_| SecretSlot::proxy_password()));
        }
        if let Some(tab) = self.settings_tab().filter(|_| certificate) {
            let certificates = tab.left_behind_certificates.drain(..);
            left.extend(certificates.map(|one| one.passphrase_slot()));
        }
        let slots = [
            (proxy, SecretSlot::proxy_password()),
            (certificate, SecretSlot::certificate_passphrase()),
            (certificate, SecretSlot::pfx_passphrase()),
        ];
        for (_, slot) in slots.into_iter().filter(|(is_forgotten, _)| *is_forgotten) {
            let page = self.model.page.as_ref();
            let is_kept = page.is_some_and(|page| {
                let mut kept = page.secrets.iter();
                kept.any(|field| field.slot == slot && field.state != FieldState::Empty)
            });
            if is_kept || left.contains(&slot) {
                let value = SecretValue::new(String::new());
                self.change(RequestChange::Secret { slot, value }, cx);
            }
        }
    }

    fn close_secrets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.model.page.clone();
        if let (Some(editor), Some(page)) = (&mut self.editor, page) {
            editor.secrets.close_all(&page, window, cx);
        }
    }

    fn follow_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        if let Some(tab) = self.settings_tab() {
            tab.follow(&page, window, cx);
        } else if let Some(fields) = self.proxy_fields() {
            fields.follow(&page, window, cx);
        }
        cx.notify();
    }
}
