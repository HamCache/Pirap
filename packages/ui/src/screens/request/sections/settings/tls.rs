use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};
use pirap_components::{Button, Check, Choice, Dropdown, code, words};
use pirap_domain::SecretSlot;
use pirap_domain::request::{ClientCertificate, RequestSettings, TlsVersion};
use pirap_text::Msg;
use pirap_themes::tokens;

use super::super::Shown;
use super::alter;
use super::proxy::{Secret, secret_row};
use super::rows::{Line, Note, Restore, toggle};
use super::typed::TypedBox;
use crate::screens::request::RequestScreen;
use crate::screens::request::model::{CertificatePart, FilePlace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    None,
    Pem,
    Pfx,
}

fn kind_of(certificate: Option<&ClientCertificate>) -> Kind {
    match certificate {
        None => Kind::None,
        Some(ClientCertificate::Pem { .. }) => Kind::Pem,
        Some(ClientCertificate::Pfx { .. }) => Kind::Pfx,
    }
}

fn empty_of(kind: Kind) -> Option<ClientCertificate> {
    match kind {
        Kind::None => None,
        Kind::Pem => Some(ClientCertificate::Pem {
            certificate: String::new(),
            key: String::new(),
            passphrase: String::new(),
            extra: Default::default(),
        }),
        Kind::Pfx => Some(ClientCertificate::Pfx {
            file: String::new(),
            passphrase: String::new(),
            extra: Default::default(),
        }),
    }
}

fn file_of(certificate: &ClientCertificate, part: CertificatePart) -> Option<&str> {
    match (certificate, part) {
        (ClientCertificate::Pem { certificate, .. }, CertificatePart::Certificate) => {
            Some(certificate)
        }
        (ClientCertificate::Pem { key, .. }, CertificatePart::Key) => Some(key),
        (ClientCertificate::Pfx { file, .. }, CertificatePart::Pfx) => Some(file),
        _ => None,
    }
}

fn clear_file(settings: &mut RequestSettings, part: CertificatePart) {
    match (&mut settings.client_certificate, part) {
        (Some(ClientCertificate::Pem { certificate, .. }), CertificatePart::Certificate) => {
            certificate.clear();
        }
        (Some(ClientCertificate::Pem { key, .. }), CertificatePart::Key) => key.clear(),
        (Some(ClientCertificate::Pfx { file, .. }), CertificatePart::Pfx) => file.clear(),
        _ => {}
    }
}

fn file_row(
    part: CertificatePart,
    settings: &RequestSettings,
    cx: &mut Context<RequestScreen>,
) -> Option<AnyElement> {
    let file = file_of(settings.client_certificate.as_ref()?, part)?;
    let (id, choose, name, restore): (_, _, _, Restore) = match part {
        CertificatePart::Certificate => (
            "config-certificate-file",
            "choose-certificate-file",
            Msg::ConfigCertificateFile,
            |settings| clear_file(settings, CertificatePart::Certificate),
        ),
        CertificatePart::Key => (
            "config-key-file",
            "choose-key-file",
            Msg::ConfigKeyFile,
            |settings| clear_file(settings, CertificatePart::Key),
        ),
        CertificatePart::Pfx => (
            "config-pfx-file",
            "choose-pfx-file",
            Msg::ConfigPfxFile,
            |settings| clear_file(settings, CertificatePart::Pfx),
        ),
    };
    let path = if file.is_empty() {
        let none = words(Msg::ConfigNoFile.text(cx)).text_color(tokens(cx).muted);
        none.into_any_element()
    } else {
        code(file.to_owned()).into_any_element()
    };
    let button = Button::new(choose, Msg::ConfigChooseFile.text(cx)).on_click(cx.listener(
        move |screen, _, window, cx| {
            screen.choose_file(FilePlace::Certificate(part), window, cx);
        },
    ));
    let control = div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1().min_w_0().overflow_hidden().child(path))
        .child(div().flex_none().child(button));
    let line = Line {
        id,
        name,
        note: Note::About(Msg::ConfigFileAbout),
        restore,
    };
    Some(line.above(control, settings, cx))
}

fn certificate_choice(settings: &RequestSettings, cx: &mut Context<RequestScreen>) -> AnyElement {
    let choice = |value, title: Msg, about: Msg| Choice::new(value, title.text(cx), about.text(cx));
    let choices = vec![
        choice(
            Kind::None,
            Msg::ConfigCertificateNone,
            Msg::ConfigCertificateNoneAbout,
        ),
        Choice::new(Kind::Pem, "PEM", Msg::ConfigPemAbout.text(cx)),
        Choice::new(Kind::Pfx, "PFX", Msg::ConfigPfxAbout.text(cx)),
    ];
    let screen = cx.entity();
    let dropdown = Dropdown::new(
        "config-certificate",
        Msg::ConfigCertificate.text(cx),
        choices,
        Some(&kind_of(settings.client_certificate.as_ref())),
        move |kind: &Kind, window, cx| {
            let kind = *kind;
            screen.update(cx, |screen, cx| screen.choose_certificate(kind, window, cx));
        },
    );
    div().w(px(180.)).child(dropdown).into_any_element()
}

pub(super) fn certificate_rows(
    shown: &mut Shown<'_>,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> Vec<AnyElement> {
    let page = shown.page;
    let settings = &page.request.settings;
    let choice = certificate_choice(settings, cx);
    let line = Line {
        id: "config-certificate",
        name: Msg::ConfigCertificate,
        note: Note::About(Msg::ConfigCertificateAbout),
        restore: |settings| settings.client_certificate = None,
    };
    let mut rows = vec![line.beside(choice, settings, cx)];
    let Some(certificate) = &settings.client_certificate else {
        return rows;
    };
    let parts = [
        CertificatePart::Certificate,
        CertificatePart::Key,
        CertificatePart::Pfx,
    ];
    rows.extend(
        parts
            .into_iter()
            .filter_map(|part| file_row(part, settings, cx)),
    );
    rows.push(secret_row(
        Secret {
            id: "config-passphrase",
            name: Msg::ConfigPassphrase,
            slot: SecretSlot::certificate_passphrase(),
            written: certificate.passphrase(),
        },
        page,
        shown.names,
        shown.secrets,
        window,
        cx,
    ));
    rows
}

pub(super) fn verify_row(
    settings: &RequestSettings,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let verify = toggle(
        "config-verify-tls",
        Msg::ConfigVerify,
        settings.verify_tls,
        |settings, is_on| settings.verify_tls = is_on,
        cx,
    );
    let note = if settings.verify_tls {
        Note::About(Msg::ConfigVerifyAbout)
    } else {
        Note::Risk(Msg::ConfigUnverified)
    };
    Line {
        id: "config-verify-tls",
        name: Msg::ConfigVerify,
        note,
        restore: |settings| settings.verify_tls = RequestSettings::default().verify_tls,
    }
    .beside(verify, settings, cx)
}

fn every_version_is_off(settings: &RequestSettings) -> bool {
    TlsVersion::ALL
        .iter()
        .all(|version| settings.tls_versions_off.contains(version))
}

fn switch_version(settings: &mut RequestSettings, version: TlsVersion, is_off: bool) {
    if !is_off {
        settings.tls_versions_off.remove(&version);
        return;
    }
    settings.tls_versions_off.insert(version);
    if every_version_is_off(settings) {
        settings.tls_versions_off.remove(&version);
    }
}

pub(super) fn versions_row(
    settings: &RequestSettings,
    cx: &mut Context<RequestScreen>,
) -> AnyElement {
    let boxes = TlsVersion::ALL.map(|version| {
        let (id, name) = match version {
            TlsVersion::V1_0 => ("config-tls-1-0", "TLS 1.0"),
            TlsVersion::V1_1 => ("config-tls-1-1", "TLS 1.1"),
            TlsVersion::V1_2 => ("config-tls-1-2", "TLS 1.2"),
            TlsVersion::V1_3 => ("config-tls-1-3", "TLS 1.3"),
        };
        let screen = cx.entity();
        let name_said = Msg::ConfigVersionOff {
            name: name.to_owned(),
        };
        Check::new(
            id,
            name_said.text(cx),
            settings.tls_versions_off.contains(&version),
            move |is_off, _, cx| {
                screen.update(cx, |screen, cx| {
                    alter(screen, cx, |settings| {
                        switch_version(settings, version, is_off);
                    });
                });
            },
        )
        .text(name)
    });
    let control = div().flex().flex_wrap().gap(px(14.)).children(boxes);
    let note = if every_version_is_off(settings) {
        Note::Wrong(Msg::ConfigNoVersion)
    } else {
        Note::About(Msg::ConfigVersionsAbout)
    };
    Line {
        id: "config-versions",
        name: Msg::ConfigVersions,
        note,
        restore: |settings| {
            settings.tls_versions_off = RequestSettings::default().tls_versions_off;
        },
    }
    .above(control, settings, cx)
}

fn names_of(typed: &str) -> impl Iterator<Item = &str> {
    typed
        .split(|c: char| c == ',' || c == ':' || c.is_whitespace())
        .filter(|name| !name.is_empty())
}

fn leave_no_version(settings: &RequestSettings) -> bool {
    let has = |is_13: bool| {
        let mut named = settings.ciphers.iter();
        named.any(|name| name.starts_with("TLS_") == is_13)
    };
    !settings.ciphers.is_empty()
        && TlsVersion::ALL.iter().all(|version| {
            settings.tls_versions_off.contains(version) || !has(*version == TlsVersion::V1_3)
        })
}

fn suites(typed: &str, settings: &mut RequestSettings) -> Result<(), Msg> {
    let is_a_name = |name: &str| {
        name.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if !names_of(typed).all(is_a_name) {
        return Err(Msg::ConfigCiphersWrong);
    }
    settings.ciphers = names_of(typed).map(str::to_owned).collect();
    if leave_no_version(settings) {
        return Err(Msg::ConfigCiphersNoVersion);
    }
    Ok(())
}

pub(super) fn ciphers_box(
    page: &crate::screens::request::model::Page,
    window: &mut Window,
    cx: &mut Context<RequestScreen>,
) -> TypedBox {
    TypedBox::new(
        "config-ciphers",
        |settings| settings.ciphers.join(", "),
        suites,
        page,
        window,
        cx,
    )
}

impl RequestScreen {
    fn choose_certificate(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.model.page.clone() else {
            return;
        };
        let current = page.request.settings.client_certificate.clone();
        if kind_of(current.as_ref()) == kind {
            return;
        }
        let Some(tab) = self.settings_tab() else {
            return;
        };
        if let Some(certificate) = current {
            tab.left_behind_certificates
                .retain(|one| kind_of(Some(one)) != kind_of(Some(&certificate)));
            tab.left_behind_certificates.push(certificate);
        }
        let mut kept = tab.left_behind_certificates.iter();
        let next = kept
            .find(|one| kind_of(Some(one)) == kind)
            .cloned()
            .or_else(|| empty_of(kind));
        if let Some(editor) = &mut self.editor {
            editor.secrets.close_all(&page, window, cx);
        }
        alter(self, cx, |settings| settings.client_certificate = next);
    }
}
