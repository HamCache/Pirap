use pirap_application::session::{ExampleWords, TreeError};
use pirap_domain::{Actor, ClientName, DocPath, Document, Event};

use crate::lab::Lab;
use crate::shop::{collection, path};

fn words() -> ExampleWords {
    ExampleWords {
        about: "about".to_owned(),
        user_id: "the user".to_owned(),
        list_posts: "posts of a user".to_owned(),
        ..ExampleWords::default()
    }
}

fn example() -> DocPath {
    path("collections/JSONPlaceholder/collection.yaml")
}

#[test]
fn the_example_collection_opens_with_its_first_request_and_is_recorded_once() {
    let lab = Lab::new([]);
    let session = lab.open();

    let made = session.create_example_collection(&words(), &Actor::User);

    assert_eq!(made, Ok(example()));
    let names: Vec<String> = session.tree().into_iter().map(|item| item.name).collect();
    assert_eq!(
        names,
        [
            "JSONPlaceholder",
            "Posts",
            "List posts",
            "Get a post",
            "List comments",
            "Create a post",
            "Replace a post",
            "Change the title",
            "Delete a post",
            "Users",
            "List users",
            "Get a user",
            "Todos",
            "List completed todos",
        ]
    );
    let first = path("collections/JSONPlaceholder/Posts/List posts.yaml");
    assert_eq!(session.request_menu().active, Some(first.clone()));
    assert_eq!(session.request_menu().tabs.len(), 1);
    assert_eq!(session.request(&first).unwrap().docs, "posts of a user");
    let (Document::Collection(group), _) = lab.on_disk(&example()).unwrap() else {
        panic!("not a Collection");
    };
    assert_eq!(group.extra.get("docs"), Some(&"about".into()));
    assert_eq!(group.variables[1].description, "the user");
    let events = lab.events();
    assert!(matches!(
        &events[..],
        [(Actor::User, Event::Saved { document, .. })] if *document == example()
    ));
}

#[test]
fn a_second_example_is_named_with_the_next_number() {
    let mine = path("collections/mine/collection.yaml");
    let taken = collection(r#"{"name":"jsonplaceholder"}"#);
    let lab = Lab::new([(mine, taken)]);
    let session = lab.open();

    let second = session.create_example_collection(&words(), &Actor::User);

    let there = path("collections/JSONPlaceholder 2/collection.yaml");
    assert_eq!(second, Ok(there.clone()));
    let (Document::Collection(group), _) = lab.on_disk(&there).unwrap() else {
        panic!("not a Collection");
    };
    assert_eq!(group.name, "JSONPlaceholder 2");
}

#[test]
fn an_actor_that_is_no_person_and_no_client_creates_nothing() {
    let lab = Lab::new([]);
    let session = lab.open();

    let refused = session.create_example_collection(&words(), &Actor::Git);

    assert_eq!(refused, Err(TreeError::MayNotCreate));
    assert!(session.tree().is_empty());
    assert!(lab.events().is_empty());
    let client = Actor::Mcp {
        client: ClientName::parse("made-up-client").unwrap(),
    };
    assert!(session.create_example_collection(&words(), &client).is_ok());
}
