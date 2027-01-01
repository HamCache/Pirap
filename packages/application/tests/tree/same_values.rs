use std::sync::Arc;

use pirap_application::session::{CarriedVariable, MovePreview, Place};
use pirap_application::testing::FakeSender;
use pirap_domain::{Actor, Carried, Delivery, DocPath};

use crate::lab::{Lab, environment as environment_with, name};
use crate::shop::{
    SECRET, collection, create, folder, orders, path, received, refund, request, returns,
    send_with, shop, users,
};

fn users_with(lab: &Lab, variables: &str) {
    let json = format!(r#"{{"name":"Users","variables":[{variables}]}}"#);
    lab.edit_outside(&users(), collection(&json));
}

fn returns_with(lab: &Lab, variables: &str) {
    let json = format!(r#"{{"name":"Returns","variables":[{variables}]}}"#);
    lab.edit_outside(&returns(), folder(&json));
}

fn deeper(file: &str) -> DocPath {
    path(&format!("collections/orders/returns/deeper/{file}"))
}

fn moved_refund() -> DocPath {
    path("collections/users/returns/refund.yaml")
}

fn new_names(told: &MovePreview, old: &str) -> Vec<String> {
    let carried = told.carried.iter().filter(|one| one.from == name(old));
    let mut new: Vec<String> = carried.map(|one| one.to.to_string()).collect();
    new.sort();
    new
}

#[test]
fn a_secret_still_goes_to_the_host_that_the_moved_folder_decides() {
    let lab = shop();
    returns_with(&lab, r#"{"name":"domain","value":"staging.test"}"#);
    let uses = r#"{"url":"{{host}}/x","auth":{"type":"bearer","token":"{{login}}"}}"#;
    lab.edit_outside(&refund(), request(uses));
    users_with(&lab, r#"{"name":"domain","value":"users.test"}"#);
    let session = lab.open();
    let before = received(&session, &refund());
    assert!(before.contains("http://staging.test/x") && before.contains(SECRET));
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&returns(), &place, &Actor::User);
    let told = moved.unwrap().told;
    assert_eq!(new_names(&told, "domain"), [] as [&str; 0]);
    assert_eq!(told.with_another_value_there, []);
    let sender = Arc::new(FakeSender::default());
    let asked = send_with(&session, &sender, &moved_refund());
    assert_eq!(sender.orders()[0].url, "http://staging.test/x");
    let is_a_secret = |one: &Delivery| matches!(one.what, Carried::Secret { .. });
    assert!(!asked.iter().any(is_a_secret), "{asked:?}");
    assert_eq!(received(&session, &moved_refund()), before);
}

#[test]
fn a_value_is_carried_twice_when_only_a_deeper_folder_decides_a_part_of_it() {
    let lab = shop();
    let inner = r#"{"name":"Deeper","variables":[{"name":"domain","value":"deeper.test"}]}"#;
    lab.edit_outside(&deeper("folder.yaml"), folder(inner));
    for request_path in [refund(), deeper("a.yaml"), deeper("b.yaml")] {
        lab.edit_outside(&request_path, request(r#"{"url":"{{host}}/x"}"#));
    }
    users_with(&lab, r#"{"name":"domain","value":"users.test"}"#);
    let session = lab.open();
    let all = [refund(), deeper("a.yaml"), deeper("b.yaml")];
    let before = all.clone().map(|one| received(&session, &one));
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&returns(), &place, &Actor::User);
    let moved = moved.unwrap();
    assert_eq!(new_names(&moved.told, "host"), ["host", "host_2"]);
    assert_eq!(new_names(&moved.told, "domain"), ["domain_2"]);
    assert_eq!(moved.told.with_another_value_there, []);
    let after = all.map(|one| {
        let there = one.moved_with(&returns(), &moved.path).unwrap();
        received(&session, &there)
    });
    assert_eq!(after, before);
}

#[test]
fn a_new_name_that_the_moved_folder_has_itself_is_not_used() {
    let lab = shop();
    returns_with(&lab, r#"{"name":"x_api_key_2","value":"of-returns"}"#);
    let uses = r#"{"url":"http://a.test/{{x_api_key}}"}"#;
    lab.edit_outside(&refund(), request(uses));
    users_with(
        &lab,
        r#"{"name":"x_api_key","value":"of-users"},{"name":"x_api_key_2","value":"of-orders"}"#,
    );
    let session = lab.open();
    let before = received(&session, &refund());
    let place = Place::at_the_end_of(&users());
    let moved = session.move_in_tree(&returns(), &place, &Actor::User);
    let told = moved.unwrap().told;
    assert_eq!(new_names(&told, "x_api_key"), ["x_api_key_3"]);
    assert_eq!(received(&session, &moved_refund()), before);
}

#[test]
fn a_name_that_cannot_keep_its_value_is_told() {
    let lab = shop();
    returns_with(
        &lab,
        r#"{"name":"base","value":"http://a.test/{{x_api_key}}"}"#,
    );
    let inner = r#"{"name":"Deeper","variables":[{"name":"x_api_key","value":"of-deeper"}]}"#;
    lab.edit_outside(&deeper("folder.yaml"), folder(inner));
    let place = Place::at_the_end_of(&users());
    let told = |url: &str| {
        let json = format!(r#"{{"url":"{url}"}}"#);
        lab.edit_outside(&deeper("a.yaml"), request(&json));
        let told = lab.open().preview_move(&returns(), &place);
        told.unwrap().with_another_value_there
    };
    assert_eq!(told("{{base}}"), [name("x_api_key")]);
    assert_eq!(told("http://a.test"), [], "no request uses it");
}

#[test]
fn a_name_without_a_value_that_gets_one_there_is_told() {
    let lab = shop();
    let uses = r#"{"name":"Create","url":"http://a.test/{{only_there}}/{{nowhere}}"}"#;
    lab.edit_outside(&create(), request(uses));
    users_with(&lab, r#"{"name":"only_there","value":"of-users"}"#);
    let place = Place::at_the_end_of(&users());
    let told = lab.open().preview_move(&create(), &place).unwrap();
    assert_eq!(told.with_a_value_only_there, [name("only_there")]);
    assert_eq!(told.with_another_value_there, []);
    assert_eq!(told.carried, [] as [CarriedVariable; 0]);
}

fn chain(variables: usize) -> Lab {
    let lab = shop();
    let links =
        (0..variables).map(|n| format!(r#"{{"name":"v{n}","value":"{{{{v{}}}}}"}}"#, n + 1));
    let last = format!(r#"{{"name":"v{variables}","value":"the-end"}}"#);
    let all: Vec<String> = links.chain([last]).collect();
    let json = format!(r#"{{"name":"Orders","variables":[{}]}}"#, all.join(","));
    lab.edit_outside(&orders(), collection(&json));
    lab.edit_outside(&create(), request(r#"{"url":"http://a.test/{{v0}}"}"#));
    lab
}

#[test]
fn a_chain_of_thousands_of_variables_is_carried_without_going_deep() {
    let lab = chain(20_000);
    let session = lab.open();
    let place = Place::at_the_end_of(&users());
    let told = session.preview_move(&create(), &place).unwrap();
    assert_eq!(told.carried.len(), 20_001);
}

#[test]
fn values_that_grow_without_end_do_not_hang_a_move() {
    let lab = shop();
    let session = lab.open();
    received(&session, &refund());
    let doubled = (0..40).map(|n| {
        format!(
            r#"{{"name":"v{n}","value":"{{{{v{0}}}}}{{{{v{0}}}}}"}}"#,
            n + 1
        )
    });
    let last = r#"{"name":"v40","value":"x"}"#.to_owned();
    let all: Vec<String> = doubled.chain([last]).collect();
    returns_with(&lab, &all.join(","));
    let uses = r#"{"url":"http://a.test/{{v0}}/{{x_api_key}}"}"#;
    for file in ["refund.yaml", "again.yaml", "more.yaml"] {
        let in_returns = path(&format!("collections/orders/returns/{file}"));
        lab.edit_outside(&in_returns, request(uses));
    }
    for stage in ["a", "b", "c"] {
        let environment = path(&format!("environments/{stage}.yaml"));
        lab.edit_outside(&environment, environment_with(&[("v40", stage)]));
    }
    session.refresh();
    let place = Place::at_the_end_of(&users());
    let moved = session
        .move_in_tree(&returns(), &place, &Actor::User)
        .unwrap();
    assert_eq!(new_names(&moved.told, "x_api_key"), ["x_api_key_2"]);
}
