use pirap_application::session::{FieldState, SecretFieldView};
use pirap_domain::SecretSlot;
use pirap_domain::request::{ClientCertificate, ProxyChoice, ProxyServer, TlsVersion};

use super::changed;
use crate::screens::request::model::{Page, RequestModel};

fn kept(slot: SecretSlot) -> SecretFieldView {
    SecretFieldView {
        slot,
        state: FieldState::OnThisComputer,
    }
}

fn own_proxy(page: &mut Page) {
    page.request.settings.proxy = ProxyChoice::Custom(ProxyServer {
        url: "http://127.0.0.1:8080".to_owned(),
        username: "shop-admin".to_owned(),
        bypass: vec!["localhost".to_owned(), "*.internal".to_owned()],
        ..ProxyServer::default()
    });
    page.secrets = vec![kept(SecretSlot::proxy_password())];
}

fn checked_less(page: &mut Page) {
    let settings = &mut page.request.settings;
    settings.verify_tls = false;
    settings.client_certificate = Some(ClientCertificate::Pem {
        certificate: "certs/client.pem".to_owned(),
        key: String::new(),
        passphrase: String::new(),
        extra: Default::default(),
    });
    settings.tls_versions_off.insert(TlsVersion::V1_2);
    settings.ciphers = vec!["ECDHE-RSA-AES128-GCM-SHA256".to_owned()];
    settings.tls_versions_off.remove(&TlsVersion::V1_0);
    page.secrets = vec![kept(SecretSlot::certificate_passphrase())];
}

fn wrong_values(page: &mut Page) {
    let settings = &mut page.request.settings;
    settings.proxy = ProxyChoice::Custom(ProxyServer::default());
    settings.tls_versions_off = TlsVersion::ALL.into_iter().collect();
}

pub(super) fn state(name: &str) -> Option<RequestModel> {
    Some(match name {
        "settings" => changed(|page| page.request.settings.timeout_ms = 30_000),
        "settings-proxy" => changed(own_proxy),
        "settings-tls" => changed(checked_less),
        "settings-wrong" => changed(wrong_values),
        _ => return None,
    })
}
