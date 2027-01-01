//! The one door out: what a method is allowed to be asked by whom, and what
//! leaves for somebody who may not see people.

use std::collections::BTreeSet;

use nocturne_cabling::op::Right;
use nocturne_places::out::{self, Assistant, Caller, Marks, Takes};
use pretty_assertions::assert_eq;
use serde_json::json;

use super::common::World;

#[tokio::test]
async fn every_method_has_a_mark_and_every_mark_a_method() {
    let world = World::new();
    let methods: BTreeSet<&str> = world
        .app
        .methods()
        .into_iter()
        .filter(|method| method.starts_with("places.") || method.starts_with("review."))
        .collect();
    let marks = world.app.state::<Marks>().all();
    let marked: BTreeSet<&str> = marks.iter().map(|mark| mark.method).collect();
    assert_eq!(methods, marked);
    assert_eq!(marks.len(), marked.len(), "one of them is marked twice");
    // Whatever changes a record takes a right that says so.
    for mark in &marks {
        let writes = matches!(
            mark.method,
            "places.set" | "places.undo" | "places.forget" | "places.secret.set" | "review.settle"
        );
        if writes {
            assert!(
                matches!(mark.takes, Takes::One(Right::Document | Right::Arrange)),
                "{}",
                mark.method
            );
        }
    }
    let apply = marks
        .iter()
        .find(|mark| mark.method == "places.apply")
        .unwrap();
    assert_eq!(apply.takes, Takes::ByOperation);
    // The model proposes: nothing that writes is a tool of its own.
    for mark in &marks {
        if matches!(
            mark.method,
            "places.undo" | "places.forget" | "places.contacts" | "places.mine" | "review.settle"
        ) || mark.method.starts_with("places.secret")
        {
            assert!(
                matches!(mark.assistant, Assistant::Never(_)),
                "{}",
                mark.method
            );
        }
    }
}

#[tokio::test]
async fn who_may_not_see_people_gets_everything_else_and_is_told() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "contact.save", "tmp": "ann", "name": "Ann Miller", "phone": "555-0101"},
            {"op": "place.save", "ref": "Closet 2A", "access": {"key": "K-12", "holder": "tmp:ann", "call": ["tmp:ann"]}},
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "8", "place": "Closet 2A"},
            {"op": "port.write", "ports": "SW-1 7", "set": {"label": "204", "sits": "Bob Stone"}},
        ]))
        .await;
    let step = world.history(json!({"limit": 1})).await[0]["step"].clone();
    let stranger = Caller {
        sees_people: false,
        ..Caller::here()
    };
    for (method, params) in [
        ("places.get", json!({"ref": "Closet 2A"})),
        ("places.get", json!({"ref": "SW-1 7"})),
        ("places.history", json!({"step": step})),
    ] {
        let whole = world.ask(method, params).await;
        let less = out::build(&world.app, &stranger, whole).unwrap();
        let text = less.to_string();
        for person in ["Ann", "555-0101", "Bob", "contact:"] {
            assert!(!text.contains(person), "{method}: {text}");
        }
        assert_eq!(less["left_out"][0]["right"], "field", "{method}: {text}");
    }
    let closet = world.get("Closet 2A").await;
    let less = out::build(&world.app, &stranger, closet).unwrap();
    assert_eq!(
        less["access"]["key"]["text"], "K-12",
        "a key hook is nobody"
    );
    assert_eq!(less.get("contacts"), None, "gone, and not an empty list");

    // Of a person alone nothing is left, so that is refused.
    let ann = world.get("Ann Miller").await;
    let err = out::build(&world.app, &stranger, ann).unwrap_err();
    assert_eq!(err.code, "forbidden");
}
