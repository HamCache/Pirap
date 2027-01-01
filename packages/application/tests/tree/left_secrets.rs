use pirap_application::ports::StopSwitch;
use pirap_application::session::{Place, WorkspaceSession};
use pirap_domain::{Actor, BranchKey, DocPath, Document, Head, SecretSlot, SecretValue};

use crate::lab::Lab;
use crate::shop::{create, folder, move_to, path, refund, request, returns, shop, users};

const LEFT: &str = "made-up-left";

fn plain() -> Document {
    request(r#"{"url":"http://a.test","auth":{"type":"basic","username":"ann"}}"#)
}

fn shop_of_plain_requests() -> Lab {
    let lab = shop();
    for path in [create(), refund()] {
        lab.edit_outside(&path, plain());
    }
    lab
}

fn password() -> SecretSlot {
    SecretSlot::parse("auth/password").unwrap()
}

fn log_in_with(session: &WorkspaceSession, path: &DocPath, kind: &str) {
    let auth = format!(r#"{{"type":"{kind}","username":"ann"}}"#);
    let change = |document: &mut Document| {
        if let Document::Request(request) = document {
            request.auth = serde_json::from_str(&auth).unwrap();
        }
    };
    session.edit_document(path, change).unwrap();
}

fn leave_a_secret(session: &WorkspaceSession, path: &DocPath) {
    log_in_with(session, path, "digest");
    let value = SecretValue::new(LEFT);
    session.set_secret_field(path, &password(), value).unwrap();
    log_in_with(session, path, "basic");
    assert!(session.draft_differences(path).is_empty());
}

fn left_at(session: &WorkspaceSession, path: &DocPath) -> Option<String> {
    log_in_with(session, path, "digest");
    let value = session.reveal_field(path, &password()).ok()?;
    Some(value.expose().to_owned())
}

#[test]
fn a_secret_left_with_its_kind_of_auth_goes_with_a_deletion() {
    for (deleted, left_on) in [(create(), create()), (returns(), refund())] {
        let lab = shop_of_plain_requests();
        let session = lab.open();
        leave_a_secret(&session, &left_on);
        session.delete_in_tree(&deleted, &Actor::User).unwrap();
        lab.edit_outside(&returns(), folder(r#"{"name":"Returns"}"#));
        lab.edit_outside(&left_on, plain());
        assert_eq!(left_at(&session, &left_on), None, "{deleted}");
    }
}

#[test]
fn a_secret_left_with_its_kind_of_auth_follows_a_move() {
    let of_users = [
        (create(), create(), path("collections/users/create.yaml")),
        (
            returns(),
            refund(),
            path("collections/users/returns/refund.yaml"),
        ),
    ];
    for (moved, left_on, target) in of_users {
        let lab = shop_of_plain_requests();
        let session = lab.open();
        leave_a_secret(&session, &left_on);
        move_to(&session, &moved, &Place::at_the_end_of(&users()));
        lab.edit_outside(&returns(), folder(r#"{"name":"Returns"}"#));
        lab.edit_outside(&left_on, plain());
        assert_eq!(left_at(&session, &left_on), None, "{moved}");
        assert_eq!(left_at(&session, &target).as_deref(), Some(LEFT));
    }
}

#[test]
fn a_secret_left_with_its_kind_of_auth_goes_when_the_draft_is_discarded() {
    let lab = shop_of_plain_requests();
    let session = lab.open();
    leave_a_secret(&session, &create());
    let place = session.document(&create()).unwrap().place;
    lab.switch_git_to("other");
    session
        .edit_document_at(&place, |document| {
            if let Document::Request(request) = document {
                "http://a.test/typed".clone_into(&mut request.url);
            }
        })
        .unwrap();
    lab.switch_git_to("main");
    session.discard_draft(&create(), &Actor::User).unwrap();
    assert_eq!(left_at(&session, &create()), None);
}

#[test]
fn a_secret_left_with_its_kind_of_auth_stays_when_the_folder_becomes_a_repository() {
    let lab = shop_of_plain_requests();
    lab.workspace.git.switch_to(Head {
        branch: BranchKey::NoGit,
        commit: None,
    });
    let session = lab.open();
    leave_a_secret(&session, &create());
    session.init_git(&StopSwitch::default()).unwrap();
    assert_eq!(left_at(&session, &create()).as_deref(), Some(LEFT));
}
