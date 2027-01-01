mod answer;
mod auth;
mod body;
mod card;
mod docs;
mod example;
mod group;
mod group_docs;
mod group_network;
mod headers;
mod leak;
mod packages;
mod params;
mod script;
mod settings;
mod visualize;

use std::collections::BTreeMap;
use std::time::Instant;

use gpui_kit::{Context, Window};
use pirap_application::session::{
    AroundRequest, CarriedVariable, Conflict, DraftView, KeptOfTheBody, MovePreview, RequestItem,
    RequestMenu, TreeItem, TreeKind,
};
use pirap_components::{Offer, Toast};
use pirap_domain::request::{Body, RawLanguage, Request};
use pirap_domain::{DocPath, HeaderEntry, Timestamp, VarName};
use pirap_text::Msg;

use crate::dev::states::NOW;
use crate::screens::request::answer::AnswerPart;
use crate::screens::request::model::{
    ChangedField, Destination, GroupChoice, MoveNote, Moving, Page, Question, RequestModel,
    RequestNotice, SavedAs,
};
use crate::screens::request::outcome::Reply;
use crate::screens::request::sections::Section;
use crate::screens::request::sidebar::example_words;
use crate::shared::Menu;
use crate::shell::Shell;

const ORDERS: &str = "collections/orders";

pub(super) fn path(text: &str) -> DocPath {
    text.parse().expect("the paths of the states are valid")
}

pub(super) fn in_orders(name: &str) -> DocPath {
    path(&format!("{ORDERS}/{name}.yaml"))
}

fn draft(changes: usize) -> Option<DraftView> {
    Some(DraftView {
        changes,
        changed_at: Timestamp::from_millis(NOW),
        conflict: None,
    })
}

fn item(path: DocPath, name: &str, method: &str, draft: Option<DraftView>) -> RequestItem {
    RequestItem {
        path,
        name: name.to_owned(),
        method: method.to_owned(),
        draft,
        problem: None,
    }
}

fn create_order(draft: Option<DraftView>) -> RequestItem {
    item(in_orders("create-order"), "Create order", "POST", draft)
}

fn new_request() -> RequestItem {
    item(path("unsaved/request.yaml"), "", "GET", draft(1))
}

fn tree() -> Vec<TreeItem> {
    let row = |path: DocPath, title: &str, kind, depth, is_open| TreeItem {
        path,
        name: title.to_owned(),
        kind,
        depth,
        is_open,
        is_shown: true,
        has_draft: false,
        problem: None,
    };
    let request = |name: &str, title: &str, method: &str, depth| {
        let kind = TreeKind::Request {
            method: method.to_owned(),
        };
        row(in_orders(name), title, kind, depth, false)
    };
    let group = |path_of: &str, title: &str, kind, depth, is_open| {
        row(path(path_of), title, kind, depth, is_open)
    };
    let (collection, folder) = (|| TreeKind::Collection, || TreeKind::Folder);
    vec![
        group(
            "collections/orders/collection.yaml",
            "Orders",
            collection(),
            0,
            true,
        ),
        request("list-orders", "List orders", "GET", 1),
        request("create-order", "Create order", "POST", 1),
        request("update-order", "Update order", "PUT", 1),
        request("cancel-order", "Cancel order", "DELETE", 1),
        request("receipt", "Receipt", "GET", 1),
        group(
            "collections/orders/realtime/folder.yaml",
            "Realtime",
            folder(),
            1,
            true,
        ),
        request("realtime/order-events", "Order events", "GET", 2),
        group(
            "collections/orders/webhooks/folder.yaml",
            "Webhooks",
            folder(),
            1,
            false,
        ),
        group(
            "collections/auth/collection.yaml",
            "Auth",
            collection(),
            0,
            false,
        ),
    ]
}

fn page(item: RequestItem, groups: &[&'static str]) -> Page {
    let request = Request {
        name: item.name.clone(),
        method: item.method.clone(),
        url: "{{base_url}}/orders".to_owned(),
        params: vec![HeaderEntry::new("notify", "true")],
        ..Request::default()
    };
    Page {
        item,
        place: None,
        request,
        around: AroundRequest {
            names: ["base_url", "order_id", "api_token"]
                .iter()
                .filter_map(|name| VarName::parse(name).ok())
                .collect(),
            environment: Some("dev".to_owned()),
            host: Some("localhost:3000".to_owned()),
            ..AroundRequest::default()
        },
        unready_files: BTreeMap::new(),
        secrets: Vec::new(),
        reply: Reply::NotSent,
        drawn: None,
        downloading: None,
        is_in_the_lock: false,
        token: None,
        schema_load: Reply::NotSent,
        groups: groups.iter().map(|&group| group.into()).collect(),
        broken: None,
        group: None,
    }
}

pub fn create() -> RequestModel {
    let shown = create_order(draft(2));
    let list = item(in_orders("list-orders"), "List orders", "GET", None);
    let receipt = item(in_orders("receipt"), "Receipt", "GET", None);
    RequestModel {
        menu: RequestMenu {
            drafts: vec![shown.clone(), new_request()],
            tree: tree().into(),
            tabs: vec![shown.clone(), receipt, new_request(), list.clone()],
            active: Some(shown.path.clone()),
            preview: Some(list.path),
        },
        page: Some(page(shown, &["Orders"])),
        notice: None,
        question: None,
        from_tree: Default::default(),
    }
}

fn saved(as_what: SavedAs) -> RequestModel {
    let mut model = create();
    let shown = create_order(None);
    model.menu.drafts.remove(0);
    model.menu.tabs[0] = shown.clone();
    model.page = Some(page(shown, &["Orders"]));
    model.notice = Some(RequestNotice::Saved(as_what));
    model
}

fn asking(question: Question) -> RequestModel {
    RequestModel {
        question: Some(question),
        ..create()
    }
}

fn going_across() -> Question {
    let carried = |from: &str, to: &str, is_secret| CarriedVariable {
        from: VarName::parse(from).expect("a state name"),
        to: VarName::parse(to).expect("a state name"),
        is_new_there: true,
        is_secret,
        is_on_this_computer: false,
    };
    Question::TreeAcross {
        name: "Create order".into(),
        group: "Users".into(),
        is_copy: false,
        told: Box::new(MovePreview {
            carried: vec![
                carried("api_key", "api_key_2", false),
                carried("page", "page", false),
                carried("token", "token", true),
            ],
            ..MovePreview::default()
        }),
    }
}

fn new_one() -> RequestModel {
    let mut model = create();
    let shown = new_request();
    model.menu.active = Some(shown.path.clone());
    model.page = Some(page(shown, &[]));
    model
}

fn reopened(body: KeptOfTheBody) -> RequestModel {
    let mut model = create();
    let shown = item(path("unsaved/request-2.yaml"), "", "POST", draft(1));
    let mut page = page(shown.clone(), &[]);
    page.request.url = "http://localhost:3000/orders".to_owned();
    page.request.params.clear();
    page.request.headers = vec![
        HeaderEntry {
            enabled: false,
            ..HeaderEntry::new("Authorization", "")
        },
        HeaderEntry::new("Content-Type", "application/json"),
        HeaderEntry::new("X-Request-Source", "checkout"),
    ];
    page.request.body = match body {
        KeptOfTheBody::Whole | KeptOfTheBody::FirstPart => Body::Raw {
            language: RawLanguage::Json,
            text: r#"{ "items": [{ "sku": "tee-black-m", "qty": 2 }] }"#.to_owned(),
            extra: Default::default(),
        },
        KeptOfTheBody::Nothing => Body::default(),
    };
    model.menu.drafts.insert(0, shown.clone());
    model.menu.tabs = vec![shown.clone()];
    model.menu.active = Some(shown.path);
    model.menu.preview = None;
    model.page = Some(page);
    model.notice = Some(RequestNotice::Reopened(body));
    model
}

fn conflict() -> RequestModel {
    let mut model = create();
    let of_a_conflict = DraftView {
        conflict: Some(Conflict::ChangedElsewhere),
        ..draft(2).expect("a draft is there")
    };
    let shown = create_order(Some(of_a_conflict));
    model.page = Some(page(shown, &["Orders"]));
    model.notice = Some(RequestNotice::ChangedOutside);
    model
}

fn changes() -> Question {
    let row = |field: &'static str, from: &'static str, to: &'static str| ChangedField {
        field: field.into(),
        from: from.into(),
        to: to.into(),
    };
    Question::Changes {
        name: "Create order".into(),
        rows: vec![
            row("params.0.value", "false", "true"),
            row("headers.1.enabled", "true", "false"),
        ],
    }
}

fn save_to() -> RequestModel {
    let choice = |path_of: &str, title: &'static str, inside: &'static str| GroupChoice {
        path: path(path_of),
        title: title.into(),
        inside: inside.into(),
    };
    let orders = "collections/orders/collection.yaml";
    let shown = new_request();
    RequestModel {
        question: Some(Question::SaveTo {
            path: shown.path,
            name: "".into(),
            groups: vec![
                choice(orders, "Orders", ""),
                choice(
                    "collections/orders/realtime/folder.yaml",
                    "Realtime",
                    "Orders",
                ),
                choice("collections/auth/collection.yaml", "Auth", ""),
            ],
            first: Some(path(orders)),
        }),
        ..new_one()
    }
}

type StateOf = fn(&str) -> Option<RequestModel>;

enum Place {
    Request(Section),
    Answer(AnswerPart),
    Group(group_docs::Shown),
}

fn changed(change: impl FnOnce(&mut Page)) -> RequestModel {
    let mut model = create();
    if let Some(page) = &mut model.page {
        change(page);
    }
    model
}

fn open_at(name: &str, now: Instant) -> Option<(RequestModel, Place)> {
    let tabs: [(Section, StateOf); 7] = [
        (Section::Params, params::state),
        (Section::Auth, auth::state),
        (Section::Headers, headers::state),
        (Section::Body, body::state),
        (Section::Script, script::state),
        (Section::Settings, settings::state),
        (Section::Docs, docs::state),
    ];
    let mut tabs = tabs.into_iter();
    let of_a_tab = tabs.find_map(|(section, state)| {
        let model = state(name)?;
        Some((model, Place::Request(section)))
    });
    let of_a_group = || {
        let (model, shown) = group_docs::state(name)?;
        Some((model, Place::Group(shown)))
    };
    of_a_tab.or_else(of_a_group).or_else(|| {
        let (model, part) = answer::state(name, now)?;
        Some((model, Place::Answer(part)))
    })
}

fn choosing_a_place() -> RequestModel {
    let place = |group: &str, name: &str, level, is_here| Destination {
        path: path(group),
        name: name.to_owned().into(),
        level,
        is_here,
    };
    let mut model = create();
    model.from_tree.moving = Some(Moving {
        item: in_orders("create-order"),
        name: "Create order".into(),
        places: vec![
            place("collections/orders/collection.yaml", "Orders", 0, true),
            place(
                "collections/orders/realtime/folder.yaml",
                "Realtime",
                1,
                false,
            ),
            place(
                "collections/orders/webhooks/folder.yaml",
                "Webhooks",
                1,
                false,
            ),
        ],
    });
    model
}

fn moved_in_the_tree() -> RequestModel {
    let mut model = create();
    model.from_tree.note = Some(MoveNote {
        words: Msg::TreeMoved {
            name: "Create order".to_owned(),
            group: "Realtime".to_owned(),
        },
        can_undo: true,
        number: 1,
    });
    model
}

pub fn show_a_group(
    shell: &mut Shell,
    name: &str,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> bool {
    let Some((model, tab)) = group::state(name).or_else(|| group_network::state(name)) else {
        return false;
    };
    shell.show(Menu::Request, cx);
    shell.request.update(cx, |screen, cx| {
        screen.set(model, window, cx);
        screen.show_group_tab(tab, window, cx);
        if name.ends_with("vars-text") {
            screen.show_as_text(window, cx);
        }
    });
    true
}

pub fn show(shell: &mut Shell, name: &str, window: &mut Window, cx: &mut Context<Shell>) -> bool {
    let empty = || {
        let mut model = create();
        model.menu.tabs.clear();
        model.menu.active = None;
        model.page = None;
        model
    };
    let mut open = None;
    let mut from_history = |body| {
        open = Some(Place::Request(Section::Headers));
        reopened(body)
    };
    let model = match name {
        "reopened" => from_history(KeptOfTheBody::Whole),
        "reopened-cut" => from_history(KeptOfTheBody::FirstPart),
        "reopened-nobody" => from_history(KeptOfTheBody::Nothing),
        "tabs" | "naming" | "card" => create(),
        "new" => new_one(),
        "empty" => empty(),
        "first" => RequestModel::default(),
        "close" => asking(Question::Close {
            path: in_orders("create-order"),
            name: "Create order".into(),
        }),
        "conflict" => conflict(),
        "save-to" => save_to(),
        "no-collections" => RequestModel::default(),
        "example" => example::state(&example_words(cx)),
        "guard" | "leak" => leak::only_movable(),
        "leakmix" => leak::mixed(),
        "leakonly" => leak::only_stuck(),
        "leakgo" => leak::to_fix(0),
        "leakdoc" => leak::to_fix(1),
        "leakdesc" => leak::to_fix(2),
        "asis" => saved(SavedAs::AsTyped),
        "moved" => saved(SavedAs::Moved {
            count: 2,
            group: "Orders".into(),
        }),
        "changes" => asking(changes()),
        "tree-menu" | "tree-rename" | "tree-drag" | "tree-into" | "tree-nodrop" => create(),
        "tree-move" => choosing_a_place(),
        "tree-across" => asking(going_across()),
        "tree-moved" => moved_in_the_tree(),
        "tree-name-taken" => create(),
        "tree-delete" => asking(Question::DeleteFromTree {
            path: in_orders("create-order"),
            name: "Create order".into(),
            kind: TreeKind::Request {
                method: "POST".to_owned(),
            },
            has_draft: true,
        }),
        _ => match open_at(name, cx.background_executor().now()) {
            Some((model, place)) => {
                open = Some(place);
                model
            }
            None => return false,
        },
    };
    shell.show(Menu::Request, cx);
    shell.request.update(cx, |screen, cx| {
        screen.set(model, window, cx);
        match open {
            Some(Place::Request(section)) => screen.show_section(section, window, cx),
            Some(Place::Answer(part)) => {
                if part == AnswerPart::Visualize {
                    screen.show_section(Section::Script, window, cx);
                }
                screen.show_part(part, cx);
                screen.see_to_the_page(window, cx);
            }
            Some(Place::Group(shown)) => shown.show(screen, window, cx),
            None => {}
        }
        if name == "naming" {
            screen.start_naming(window, cx);
        }
        if name == "card" {
            card::open(window, cx);
        }
        screen.preview_the_tree(name, in_orders("create-order"), window, cx);
    });
    if name == "tree-name-taken" {
        let label = Msg::TreeMoveAs {
            name: "Create order 2".to_owned(),
        };
        let offer = Toast::Offer(Msg::ToastNameTaken, Offer::new(label, |_, _| {}));
        shell.toasts.update(cx, |toasts, cx| toasts.show(offer, cx));
    }
    if name == "example" {
        let made = Msg::ExampleCreated {
            name: "JSONPlaceholder".to_owned(),
        };
        shell
            .toasts
            .update(cx, |toasts, cx| toasts.show(Toast::Done(made), cx));
    }
    true
}
