use pirap_application::ports::CertificateFiles;
use pirap_application::session::{
    AroundGroup, FieldState, GroupCounts, NewRequestPresets, Preset, ProxyAbove, RowFiles,
    SecretFieldView, SecretOfACollection, SecretPlace,
};
use pirap_domain::request::{ProxyChoice, ProxyServer};
use pirap_domain::{
    CertificateId, CertificateKind, CertificateRow, DocPath, Group, Presets, SecretSlot, VarName,
};

use super::{create, item, page, path};
use crate::screens::request::group::GroupTab;
use crate::screens::request::model::{GroupPage, RequestModel};

const HOSTS: [(&str, &str, CertificateKind); 2] = [
    ("pay", "pay.example.com", CertificateKind::Pem),
    ("partner", "*.partner.example.com", CertificateKind::Pfx),
];

fn orders() -> DocPath {
    path("collections/orders/collection.yaml")
}

fn refunds() -> DocPath {
    path("collections/orders/refunds/folder.yaml")
}

fn own_proxy() -> ProxyChoice {
    ProxyChoice::Custom(ProxyServer {
        url: "http://proxy.example.com:3128".to_owned(),
        username: "ci-user".to_owned(),
        bypass: vec!["localhost".to_owned(), "*.internal".to_owned()],
        ..ProxyServer::default()
    })
}

fn id(text: &str) -> CertificateId {
    CertificateId::parse(text).expect("the ids of the states are valid")
}

fn collection() -> Group {
    let rows = HOSTS.map(|(name, host, kind)| CertificateRow {
        host: host.to_owned(),
        ..CertificateRow::new(id(name), kind)
    });
    Group {
        name: "Orders".to_owned(),
        presets: Presets {
            method: Some("POST".to_owned()),
            url: Some("{{base_url}}/orders".to_owned()),
            ..Presets::default()
        },
        proxy: own_proxy(),
        client_certificates: rows.into(),
        ..Group::default()
    }
}

fn files(are_here: bool) -> Vec<RowFiles> {
    let pem = CertificateFiles::Pem {
        certificate: "/Users/me/certs/pay.pem".to_owned(),
        key: "/Users/me/certs/pay.key".to_owned(),
    };
    let pfx = CertificateFiles::Pfx("/Users/me/certs/partner.p12".to_owned());
    vec![
        RowFiles {
            id: id("pay"),
            files: are_here.then_some(pem),
            are_here,
        },
        RowFiles {
            id: id("partner"),
            files: Some(pfx),
            are_here: true,
        },
    ]
}

fn variable(name: &str) -> VarName {
    VarName::parse(name).expect("the names of the states are valid")
}

fn secrets() -> Vec<SecretOfACollection> {
    let kept = |path, title: &str, slot, place, is_here| SecretOfACollection {
        path,
        title: title.to_owned(),
        slot,
        place,
        is_here,
    };
    let of_a_variable = |path, title, name, is_here| {
        let name = variable(name);
        let slot = SecretSlot::variable(&name);
        kept(path, title, slot, SecretPlace::Variable(name), is_here)
    };
    let of_a_row = |(name, host, _): (&str, &str, CertificateKind), is_here| {
        let slot = SecretSlot::certificate_of_a_row(&id(name));
        let host = host.to_owned();
        let place = SecretPlace::Certificate { id: id(name), host };
        kept(orders(), "Orders", slot, place, is_here)
    };
    let of_a_proxy = |path, title, is_here| {
        let slot = SecretSlot::proxy_password();
        kept(path, title, slot, SecretPlace::Proxy, is_here)
    };
    vec![
        of_a_variable(orders(), "Orders", "partner_key", true),
        of_a_proxy(orders(), "Orders", true),
        of_a_row(HOSTS[0], false),
        of_a_row(HOSTS[1], true),
        of_a_variable(refunds(), "Refunds", "refund_pin", false),
        of_a_proxy(refunds(), "Refunds", false),
    ]
}

fn shown(path: DocPath, group: Group, around: AroundGroup, are_here: bool) -> RequestModel {
    let mut model = create();
    let item = item(path, &group.name, "", None);
    let mut page = page(item.clone(), &["Orders"]);
    page.request.settings.proxy = group.proxy.clone();
    let secrets = secrets();
    let own = secrets.iter().filter(|secret| secret.path == item.path);
    page.secrets = own
        .map(|secret| SecretFieldView {
            slot: secret.slot.clone(),
            state: if secret.is_here {
                FieldState::OnThisComputer
            } else {
                FieldState::Empty
            },
        })
        .collect();
    page.group = Some(Box::new(GroupPage {
        as_text: None,
        group,
        around,
        secrets,
        certificate_files: files(are_here),
        rows: Vec::new(),
    }));
    model.menu.drafts.clear();
    model.menu.tabs = vec![item.clone()];
    model.menu.active = Some(item.path);
    model.menu.preview = None;
    model.page = Some(page);
    model
}

fn a_collection(are_here: bool) -> RequestModel {
    shown(orders(), collection(), AroundGroup::default(), are_here)
}

fn a_folder(presets: Presets, proxy: ProxyChoice) -> RequestModel {
    let of_orders = |value: &str| {
        Some(Preset {
            value: value.to_owned(),
            path: orders(),
            title: "Orders".to_owned(),
        })
    };
    let around = AroundGroup {
        counts: GroupCounts {
            requests: 3,
            ..GroupCounts::default()
        },
        proxy_above: Some(ProxyAbove {
            path: orders(),
            title: "Orders".to_owned(),
            proxy: own_proxy(),
        }),
        presets_above: NewRequestPresets {
            method: of_orders("POST"),
            url: of_orders("{{base_url}}/orders"),
        },
        ..AroundGroup::default()
    };
    let group = Group {
        name: "Refunds".to_owned(),
        presets,
        proxy,
        ..Group::default()
    };
    shown(refunds(), group, around, true)
}

pub(super) fn state(name: &str) -> Option<(RequestModel, GroupTab)> {
    let own_presets = Presets {
        method: Some("GET".to_owned()),
        url: Some("{{base_url}}/refunds".to_owned()),
        ..Presets::default()
    };
    Some(match name {
        "presets" => (a_collection(true), GroupTab::Presets),
        "proxy" => (a_collection(true), GroupTab::Proxy),
        "certs" => (a_collection(true), GroupTab::Certificates),
        "certs-missing" => (a_collection(false), GroupTab::Certificates),
        "secrets" => (a_collection(true), GroupTab::Secrets),
        "folder" => (
            a_folder(Presets::default(), ProxyChoice::default()),
            GroupTab::Settings,
        ),
        "folder-own" => (a_folder(own_presets, own_proxy()), GroupTab::Settings),
        _ => return None,
    })
}
