//! What must hold on a campus: 500 devices, 25,000 ports, 20,000 cables, all
//! made here. The times allowed are generous, because a test machine is slow
//! and builds without optimizing; the real ones stand in
//! `docs/dev/features/places.md` and come from
//!
//! ```bash
//! cargo test --release -p nocturne-places --test places speed -- --nocapture --test-threads 1
//! ```

use std::time::{Duration, Instant};

use nocturne_app::inventory;
use nocturne_app::util::now_ms;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, names, problems, rows};

/// What a release build is asked for, and so many times that here.
const PATIENCE: u32 = if cfg!(debug_assertions) { 30 } else { 4 };

async fn within<T>(what: &str, most: Duration, work: impl Future<Output = T>) -> T {
    let start = Instant::now();
    let done = work.await;
    let took = start.elapsed();
    println!("{what}: {took:?} of {most:?}");
    assert!(
        took < most * PATIENCE,
        "{what} took {took:?}, and {most:?} is wanted of a release build"
    );
    done
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// Ten buildings of ten closets; in each closet five switches of 50 ports and
/// four panels, and forty cords from each switch. The switches are devices
/// of the inventory.
async fn campus(world: &World) -> Vec<String> {
    let mut places = Vec::new();
    for b in 0..10 {
        places.push(json!({"op": "place.save", "tmp": format!("b{b}"), "name": format!("Building {b}"), "kind": "building"}));
        for c in 0..10 {
            places.push(json!({"op": "place.save", "name": format!("Closet {b}.{c}"), "kind": "closet", "parent": format!("tmp:b{b}")}));
        }
    }
    world.write(places.into()).await;
    let mut ids = Vec::new();
    let mut things = Vec::new();
    for n in 0..500 {
        let name = format!("SW-{n}");
        ids.push(world.device(&name).await);
        let closet = format!("Closet {}.{}", n / 50, (n / 5) % 10);
        things.push(json!({"op": "gear.save", "ref": name, "kind": "switch", "ports": "48p+2x", "place": closet}));
        things.push(json!({"op": "gear.save", "name": format!("Panel {n}"), "kind": "panel", "ports": "48", "place": closet}));
    }
    world.write(things.into()).await;
    let cables: Vec<Value> = (0..500)
        .map(|n| json!({"op": "cable.connect", "a": format!("SW-{n} 1-40"), "b": format!("Panel {n} 1-40")}))
        .collect();
    within(
        "20,000 cables of 500 ranges in one step",
        ms(5_000),
        world.write(cables.into()),
    )
    .await;
    ids
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_campus_answers_while_somebody_waits() {
    let world = World::new();
    let ids = campus(&world).await;
    let ask = |method: &'static str, params: Value| world.ask(method, params);

    let list = within("places.list", ms(50), ask("places.list", json!({}))).await;
    assert_eq!(list["places"].as_array().unwrap().len(), 110);
    within(
        "places.summary, every closet",
        ms(100),
        ask("places.summary", json!({"level": "closet"})),
    )
    .await;
    within(
        "places.get, a building",
        ms(50),
        ask("places.get", json!({"ref": "Building 3"})),
    )
    .await;
    let all = within(
        "places.contents, a page of everything",
        ms(100),
        ask("places.contents", json!({"limit": 200})),
    )
    .await;
    assert_eq!(all["total"], 1_000);
    let of = within(
        "places.of, 500 devices",
        ms(50),
        ask("places.of", json!({"device_ids": ids})),
    )
    .await;
    assert!(rows(&of).iter().all(|row| !row["place"].is_null()));
    within(
        "places.history, a building",
        ms(50),
        ask("places.history", json!({"ref": "Building 3"})),
    )
    .await;

    for q in ["sw-3", "panel", "nothing like it"] {
        within(
            &format!("places.search, “{q}”"),
            ms(100),
            ask("places.search", json!({ "q": q })),
        )
        .await;
    }
    within(
        "places.where, 500 names",
        ms(200),
        ask(
            "places.where",
            json!({"queries": (0..500).map(|n| format!("SW-{n}")).collect::<Vec<_>>()}),
        ),
    )
    .await;
    within("review.summary", ms(50), ask("review.summary", json!({}))).await;

    // One cord, on a campus that has twenty thousand of them.
    within(
        "one cable written",
        ms(100),
        world.write(json!([{"op": "cable.connect", "a": "SW-7 41", "b": "Panel 7 41"}])),
    )
    .await;
    // One device that says something new costs that device and not all.
    inventory::update_state(&world.app, &ids[9], |state| {
        state.reachable = Some(true);
        state.last_checked = Some(now_ms());
    })
    .unwrap();
    within(
        "one device renamed and found by its new name",
        ms(100),
        async {
            world
                .ask("devices.update", json!({"id": ids[9], "name": "SW-NEW"}))
                .await;
            world.get("SW-NEW").await;
        },
    )
    .await;

    // Forty switches to another building, shown and written.
    let things: Vec<String> = (100..140).map(|n| format!("SW-{n}")).collect();
    within(
        "forty switches to a building",
        ms(200),
        ask("places.set", json!({"things": things, "to": "Building 9"})),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ten_thousand_rows_are_shown_and_written_and_the_store_is_hardly_held() {
    // On a disk: that is what the store waits for.
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    let ops: Vec<Value> = (0..10_000)
        .map(|n| json!({"op": "gear.save", "name": format!("CAM-{n}"), "kind": "camera", "model": "IPC", "place": if n % 2 == 0 { "Closet 2A" } else { "Building C" }}))
        .collect();
    let shown = within(
        "10,000 rows shown",
        ms(2_000),
        world.ask("places.apply", json!({"ops": ops, "dry_run": true})),
    )
    .await;
    assert_eq!(shown["counts"]["new"], 10_000);

    // Somebody else asks the store something all the while.
    let store = world.app.store().clone();
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let waiting = std::thread::spawn(move || {
        let mut longest = Duration::ZERO;
        while stopped.try_recv().is_err() {
            let start = Instant::now();
            store
                .with(|conn| conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0)))
                .unwrap();
            longest = longest.max(start.elapsed());
            std::thread::sleep(Duration::from_millis(1));
        }
        longest
    });
    let hash = shown["hash"].clone();
    let written = within(
        "10,000 rows written",
        ms(3_000),
        world.ask("places.apply", json!({"ops": ops, "hash": hash})),
    )
    .await;
    stop.send(()).unwrap();
    let longest = waiting.join().unwrap();
    println!("the store was held for {longest:?} of 500ms");
    assert!(longest < ms(500) * PATIENCE, "{longest:?}");

    within(
        "10,000 rows taken back",
        ms(5_000),
        world.ask("places.undo", json!({"step": written["step"]})),
    )
    .await;
    let left = world
        .ask("places.contents", json!({"ref": "Closet 2A"}))
        .await;
    assert_eq!(left["total"], 0);
    world.app.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_list_of_ten_thousand_rows_is_read_while_somebody_waits() {
    let world = World::new();
    world.campus().await;
    let mut list = String::from("Name;Building;Floor;Model;Hangs on;Port;Remarks\n");
    for n in 0..8_800 {
        list.push_str(&format!(
            "CAM-{n};Building {};{};IPC-{};{};none\n",
            ["B", "C", "D"][n % 3],
            n % 4,
            n % 7,
            // A cable more for each of them would be more than one step takes.
            if n % 10 == 0 {
                ";".to_owned()
            } else {
                format!("UM-{};{}", n / 8, n % 8 + 1)
            }
        ));
    }
    for n in 0..1_200 {
        list.push_str(&format!("UM-{n};Building B;;GS108;;;\n"));
    }
    let reading = within(
        "a list of 10,000 rows read",
        ms(2_000),
        world.ask("places.read", json!({"text": list})),
    )
    .await;
    assert_eq!(reading["counts"]["new"], 10_000, "{}", reading["questions"]);
    let written = within(
        "and written",
        ms(3_000),
        world.ask(
            "places.apply",
            json!({"reading": {"id": reading["id"]}, "hash": reading["hash"]}),
        ),
    )
    .await;
    assert!(written["step"].is_number());
}

#[tokio::test]
async fn more_than_there_is_room_for_is_refused_in_words() {
    let world = World::new();
    world.campus().await;
    let op = json!({"op": "place.save", "ref": "Building C", "number": "1"});
    let err = world
        .refused("places.apply", json!({"ops": vec![op; 20_001]}))
        .await;
    assert!(
        err.message.contains("20001") && err.message.contains("20000"),
        "{err}"
    );

    let long = "x".repeat(201);
    let note = "n".repeat(64 * 1024 + 1);
    let asked = world
        .preview(json!([
            {"op": "place.save", "ref": "Building C", "name": long},
            {"op": "place.save", "ref": "Building C", "notes": note},
            {"op": "gear.save", "name": "Big", "kind": "panel", "ports": "1000", "place": "Building C"},
            {"op": "cable.connect", "a": ["Big 1-1000", "Big 1"], "b": {"text": "away"}},
        ]))
        .await;
    for i in [0, 1] {
        assert_eq!(problems(&asked, i)[0].1, "too_long", "{asked}");
    }
    assert!(problems(&asked, 0)[0].2.contains("200"), "{asked}");
    assert_eq!(
        problems(&asked, 3)[0].2,
        "1001 ports at once; 1000 is the most."
    );

    // Twenty levels, and not one more.
    let mut ops = vec![json!({"op": "place.save", "tmp": "l1", "name": "L1", "kind": "area"})];
    for n in 2..=22 {
        ops.push(json!({"op": "place.save", "tmp": format!("l{n}"), "name": format!("L{n}"), "kind": "area", "parent": format!("tmp:l{}", n - 1)}));
    }
    let asked = world.preview(ops.into()).await;
    assert_eq!(asked["ops"][19]["status"], "new");
    assert_eq!(problems(&asked, 20)[0].1, "too_deep");
    assert!(problems(&asked, 20)[0].2.contains("20 is the most"));
    assert_eq!(asked["ops"][21]["status"], "stopped");
    assert_eq!(
        names(&world.ask("places.list", json!({})).await["places"]).len(),
        4
    );
}
