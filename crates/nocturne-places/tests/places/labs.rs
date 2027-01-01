//! A lab is not the campus: on a side of its own, and gone when it is gone.

use nocturne_app::App;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::common::{World, names, problems, until};

/// The application with somebody in it who keeps one lab, until it is
/// deleted.
pub fn with_a_lab() -> (World, Arc<AtomicBool>, Arc<AtomicUsize>) {
    let there = Arc::new(AtomicBool::new(true));
    let asked = Arc::new(AtomicUsize::new(0));
    let (answer, asking) = (there.clone(), asked.clone());
    let world = World::with(move |builder| {
        builder.router.add("labs.list", move |_: App, _: Value| {
            let there = answer.load(Ordering::SeqCst);
            asking.fetch_add(1, Ordering::SeqCst);
            async move {
                Ok(if there {
                    json!([{"id": "lab1", "name": "Demo"}])
                } else {
                    json!([])
                })
            }
        });
    });
    (world, there, asked)
}

pub async fn lab_and_campus(world: &World) {
    world.campus().await;
    world.device("SW-1").await;
    world
        .device_with(
            json!({"name": "R1", "transport": "sim", "lab": {"lab_id": "lab1", "node": "R1"}}),
        )
        .await;
    world
        .write(json!([
            {"op": "place.save", "tmp": "l", "name": "Demo lab", "kind": "site", "lab_id": "lab1"},
            {"op": "place.save", "name": "Lab rack", "kind": "rack", "parent": "tmp:l"},
            {"op": "gear.put", "ref": "R1", "place": "tmp:l"},
        ]))
        .await;
}

#[tokio::test]
async fn a_lab_device_never_goes_into_a_real_place() {
    let (world, ..) = with_a_lab();
    lab_and_campus(&world).await;
    for (op, code) in [
        (
            json!({"op": "gear.put", "ref": "R1", "place": "Closet 2A"}),
            "lab_in_real",
        ),
        (
            json!({"op": "gear.put", "ref": "SW-1", "place": "Lab rack"}),
            "lab_in_real",
        ),
        // The rack alone may go over, what stands in the lab may not.
        (
            json!({"op": "place.move", "ref": "Demo lab", "to": "Building B"}),
            "lab_in_real",
        ),
        (
            json!({"op": "place.save", "name": "Another", "kind": "site", "lab_id": "no such lab"}),
            "not_found",
        ),
    ] {
        let asked = world.preview(json!([op])).await;
        assert_eq!(asked["ops"][0]["status"], "stopped", "{asked}");
        assert_eq!(problems(&asked, 0)[0].1, code, "{asked}");
    }
    // In no number of the campus and on no tile of it, nor what nobody put
    // anywhere yet.
    world
        .device_with(
            json!({"name": "R2", "transport": "sim", "lab": {"lab_id": "lab1", "node": "R2"}}),
        )
        .await;
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(
        list["without_place"], 1,
        "SW-1, and not the lab's R1 and R2"
    );
    let tray = world
        .ask("places.contents", json!({"tray": "without_place"}))
        .await;
    assert_eq!(names(&tray["rows"]), ["SW-1"], "the same that are counted");
    let tiles = world
        .ask("places.summary", json!({"level": "building"}))
        .await;
    assert_eq!(names(&tiles["rows"]), ["Building B", "Building C"]);
    let lab = world
        .ask(
            "places.summary",
            json!({"level": "building", "in": "Demo lab"}),
        )
        .await;
    assert_eq!(names(&lab["rows"]), ["Demo lab"], "asked for by name");
}

#[tokio::test]
async fn a_deleted_lab_takes_its_records_along_and_nothing_else() {
    let (world, there, asked) = with_a_lab();
    // It is asked once at the start, for labs that went while nobody was here.
    // Only what it does after that is done because of the event.
    until("the first look round", async || {
        asked.load(Ordering::SeqCst) > 0
    })
    .await;
    lab_and_campus(&world).await;
    there.store(false, Ordering::SeqCst);
    world.app.publish(
        "labs.changed",
        &json!({"reason": "deleted", "lab_id": "lab1"}),
    );
    until("the lab's places went with it", async || {
        let list = world.ask("places.list", json!({})).await;
        list["places"].as_array().unwrap().len() == 4
    })
    .await;
    let last = world.history(json!({"limit": 1})).await[0].clone();
    assert_eq!(
        last["title"],
        "Removed 2 places and 1 thing of a lab that was deleted"
    );
    assert_eq!(last["by"]["kind"], "nocturne");
    assert_eq!(last["can_undo"], false, "{last}");
    assert_eq!(last["why_not"], "The lab it was in is gone");
}

/// Somebody makes a lab, and writes a place in it, just while the list of labs
/// is under way that does not have it yet.
#[tokio::test]
async fn a_lab_made_while_the_list_was_under_way_is_not_taken_for_a_deleted_one() {
    /// What the list says: both while `places.apply` asks, and only the first
    /// to whoever asks first after `late` was set.
    const BOTH: [&str; 2] = ["lab1", "lab2"];
    let late = Arc::new(AtomicBool::new(false));
    let gone = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicUsize::new(0));
    let asked = Arc::new(AtomicUsize::new(0));
    let world = {
        let (late, gone, done, asked) = (late.clone(), gone.clone(), done.clone(), asked.clone());
        World::with(move |builder| {
            builder.router.add("labs.list", move |app: App, _: Value| {
                let is_late = late.swap(false, Ordering::SeqCst);
                let lab1_gone = gone.load(Ordering::SeqCst);
                let (done, asked) = (done.clone(), asked.clone());
                async move {
                    asked.fetch_add(1, Ordering::SeqCst);
                    if is_late {
                        // Read, and not yet answered.
                        app.rpc(
                            "places.apply",
                            json!({"ops": [{"op": "place.save", "name": "New lab", "kind": "site", "lab_id": "lab2"}]}),
                        )
                        .await?;
                        done.fetch_add(1, Ordering::SeqCst);
                        return Ok(json!([]));
                    }
                    let all = BOTH
                        .iter()
                        .filter(|id| !(lab1_gone && **id == "lab1"))
                        .map(|id| json!({"id": id, "name": id}))
                        .collect::<Vec<_>>();
                    Ok(json!(all))
                }
            });
        })
    };
    until("the first look round", async || {
        asked.load(Ordering::SeqCst) > 0
    })
    .await;
    lab_and_campus(&world).await;
    gone.store(true, Ordering::SeqCst);
    late.store(true, Ordering::SeqCst);
    world.app.publish(
        "labs.changed",
        &json!({"reason": "deleted", "lab_id": "lab1"}),
    );
    until("the places of the one that was deleted went", async || {
        let list = world.ask("places.list", json!({})).await;
        !names(&list["places"]).contains(&"Demo lab".to_owned())
    })
    .await;
    assert_eq!(done.load(Ordering::SeqCst), 1);
    let list = world.ask("places.list", json!({})).await;
    assert!(
        names(&list["places"]).contains(&"New lab".to_owned()),
        "{list}"
    );
}

/// A list of labs that cannot be read says nothing about which are gone.
#[tokio::test]
async fn a_list_of_labs_that_fails_takes_nothing_away() {
    let fails = Arc::new(AtomicBool::new(false));
    let asked = Arc::new(AtomicUsize::new(0));
    let (failing, asking) = (fails.clone(), asked.clone());
    let world = World::with(move |builder| {
        builder.router.add("labs.list", move |_: App, _: Value| {
            let fails = failing.load(Ordering::SeqCst);
            asking.fetch_add(1, Ordering::SeqCst);
            async move {
                if fails {
                    return Err(nocturne_app::AppError::internal("a lab cannot be read"));
                }
                Ok(json!([{"id": "lab1", "name": "Demo"}]))
            }
        });
    });
    until("the first look round", async || {
        asked.load(Ordering::SeqCst) > 0
    })
    .await;
    lab_and_campus(&world).await;
    let (before, last) = (
        world.ask("places.list", json!({})).await,
        world.history(json!({"limit": 1})).await,
    );
    fails.store(true, Ordering::SeqCst);
    // The second time it is asked, the first is over and done with.
    for _ in 0..2 {
        let so_far = asked.load(Ordering::SeqCst);
        world.app.publish(
            "labs.changed",
            &json!({"reason": "deleted", "lab_id": "lab2"}),
        );
        until("it was asked", async || {
            asked.load(Ordering::SeqCst) > so_far
        })
        .await;
    }
    let after = world.ask("places.list", json!({})).await;
    assert_eq!(after["places"], before["places"]);
    assert_eq!(world.history(json!({"limit": 1})).await, last);
}
