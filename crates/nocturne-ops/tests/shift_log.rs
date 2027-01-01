//! The shift log through `App::rpc`: one line, and everywhere it goes.

mod common;

use common::{With, alert, fixture, lab, rpc};
use nocturne_app::App;
use nocturne_app::util::now_ms;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 3_600_000;

fn texts(listed: &Value) -> Vec<String> {
    listed["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap().to_string())
        .collect()
}

/// The lines of the log that stand on an incident's timeline.
fn on_the_timeline(incident: &Value) -> Vec<(String, i64, String)> {
    incident["timeline"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["source"]["from"] == json!("ops.log"))
        .map(|entry| {
            (
                entry["text"].as_str().unwrap().to_string(),
                entry["ts"].as_i64().unwrap(),
                entry["author"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

async fn refused(app: &App, params: Value) -> nocturne_app::AppError {
    match app.rpc("ops.log.add", params).await {
        Ok(answer) => panic!("it should have been refused, and was stored: {answer}"),
        Err(err) => err,
    }
}

#[tokio::test]
async fn a_line_knows_its_time_its_author_and_what_was_on_the_screen() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let mut raised = alert("a1", &two, "critical", now_ms() - HOUR);
    raised["title"] = json!("SW2 is down");
    fixture(app).alerts.lock().push(raised);

    let before = now_ms();
    let line = rpc(
        app,
        "ops.log.add",
        json!({"text": "  No light on the rack ", "author": "Sara", "device_id": one}),
    )
    .await;
    assert_eq!(line["text"], "No light on the rack");
    assert_eq!(line["author"], "Sara");
    assert_eq!(line["device"]["name"], "SW1");
    assert!((before..=now_ms()).contains(&line["at"].as_i64().unwrap()));

    // About an alert is about its device too.
    let at = now_ms() - 20 * MINUTE;
    let call = rpc(
        app,
        "ops.log.add",
        json!({"called": "the guard of Building B", "text": "lights are on again", "at": at,
               "author": "Sara", "alert_id": "a1"}),
    )
    .await;
    assert_eq!(call["called"], "the guard of Building B");
    assert_eq!(call["at"], json!(at));
    assert_eq!(call["alert"], json!({"id": "a1", "title": "SW2 is down"}));
    assert_eq!(call["device"]["name"], "SW2");

    // Newest first, by when it happened and not by when it was written.
    let listed = rpc(app, "ops.log.list", json!({})).await;
    assert_eq!(
        texts(&listed),
        ["No light on the rack", "lights are on again"]
    );
    for (params, found) in [
        (json!({"device_id": one}), vec!["No light on the rack"]),
        (json!({"alert_id": "a1"}), vec!["lights are on again"]),
        (json!({"query": "guard"}), vec!["lights are on again"]),
        (json!({"query": "sw2"}), vec!["lights are on again"]),
        (json!({"since": at + 1}), vec!["No light on the rack"]),
        (json!({"until": at}), vec![]),
        (
            json!({"since": at, "until": at + 1}),
            vec!["lights are on again"],
        ),
    ] {
        let listed = rpc(app, "ops.log.list", params.clone()).await;
        assert_eq!(texts(&listed), found, "{params}");
    }

    // The search on every page finds it, by what was said and by whom.
    let found = rpc(app, "search.query", json!({"q": "guard lights"})).await;
    assert_eq!(found["log"].as_array().unwrap().len(), 1);
    assert_eq!(found["log"][0]["id"], call["id"]);
}

#[tokio::test]
async fn a_line_that_says_nothing_or_too_much_or_what_has_not_happened_is_refused() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    assert_eq!(
        refused(app, json!({"text": "  ", "author": "Sara"}))
            .await
            .code,
        "invalid"
    );
    let err = refused(app, json!({"text": "x".repeat(2_001)})).await;
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("at most 2000"), "{}", err.message);
    let err = refused(app, json!({"text": "Hello", "author": "x".repeat(201)})).await;
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("at most 200 "), "{}", err.message);
    let err = refused(app, json!({"text": "Tomorrow", "at": now_ms() + HOUR})).await;
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("future"), "{}", err.message);
    assert_eq!(
        refused(app, json!({"text": "Ghost", "device_id": "gone"}))
            .await
            .code,
        "not_found"
    );
    assert_eq!(
        refused(app, json!({"text": "Ghost", "alert_id": "gone"}))
            .await
            .code,
        "not_found"
    );
    assert_eq!(texts(&rpc(app, "ops.log.list", json!({})).await).len(), 0);

    // A line is never held up by another feature: without the alerts it is
    // stored with the alert's id and without its title.
    fixture(app).fail("alerts.get");
    let line = rpc(
        app,
        "ops.log.add",
        json!({"text": "Called back", "alert_id": "a1"}),
    )
    .await;
    assert_eq!(line["alert"], json!({"id": "a1", "title": ""}));
}

#[tokio::test]
async fn a_line_goes_into_the_incident_that_has_its_device() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let started = now_ms() - HOUR;
    let incident = rpc(
        app,
        "incidents.create",
        json!({"title": "Building B dark", "started_at": started, "device_ids": [one]}),
    )
    .await;
    let line = rpc(
        app,
        "ops.log.add",
        json!({"called": "the guard", "text": "no light on the rack", "author": "Sara",
               "device_id": one, "at": started + MINUTE}),
    )
    .await;
    // About something else, and about nothing: neither belongs there.
    rpc(
        app,
        "ops.log.add",
        json!({"text": "Printer on the second floor", "device_id": two}),
    )
    .await;
    rpc(app, "ops.log.add", json!({"text": "Coffee is out"})).await;
    let read = rpc(app, "incidents.get", json!({"id": incident["id"]})).await;
    assert_eq!(line["incident_ids"], json!([incident["id"]]));
    let said = [(
        "Called the guard: no light on the rack".to_string(),
        started + MINUTE,
        "Sara".to_string(),
    )];
    assert_eq!(on_the_timeline(&read), said);

    // Gathering again does not write it twice.
    let synced = rpc(app, "incidents.sync", json!({"id": incident["id"]})).await;
    assert_eq!(on_the_timeline(&synced), said);

    // An incident that somebody opens afterwards takes it up.
    let later = rpc(
        app,
        "incidents.create",
        json!({"title": "Opened when there was time", "started_at": started, "device_ids": [one]}),
    )
    .await;
    assert_eq!(on_the_timeline(&later), said);

    // Taken back, it is gone from both.
    rpc(app, "ops.log.delete", json!({"id": line["id"]})).await;
    for incident in [&incident, &later] {
        let read = rpc(app, "incidents.get", json!({"id": incident["id"]})).await;
        assert_eq!(on_the_timeline(&read), []);
        let synced = rpc(app, "incidents.sync", json!({"id": incident["id"]})).await;
        assert_eq!(on_the_timeline(&synced), []);
    }
}

#[tokio::test]
async fn the_lines_of_a_shift_stand_first_in_its_handover() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let until = now_ms() - HOUR;
    let since = until - 8 * HOUR;
    for (text, at) in [
        ("Second", since + 2 * HOUR),
        ("First", since),
        ("The shift before", since - 1),
        ("The shift after", until),
    ] {
        rpc(
            app,
            "ops.log.add",
            json!({"text": text, "at": at, "author": "Sara", "device_id": one}),
        )
        .await;
    }
    let saved = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "author": "Sara"}),
    )
    .await;
    let stored: Vec<&str> = saved["data"]["log"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap())
        .collect();
    assert_eq!(stored, ["First", "Second"], "a shift is read forwards");
    let first = &saved["data"]["sheet"]["sections"][0];
    assert_eq!(first["id"], "log");
    let read: Vec<String> = first["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            line["parts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|part| part["text"].as_str().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(read, ["First (SW1) — Sara", "Second (SW1) — Sara"]);

    // The next shift reads its own lines, and the ones it has read already
    // are not repeated, also where it reaches back into this one.
    let next = rpc(
        app,
        "handover.generate",
        json!({"since": since + HOUR, "until": until + 1}),
    )
    .await;
    let known: Vec<bool> = next["log"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["known"] == json!(true))
        .collect();
    assert_eq!(known, [true, false]);
}

#[tokio::test]
async fn the_trail_says_that_a_line_was_written_and_not_what_it_said() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let mut events = app.subscribe();
    let line = rpc(
        app,
        "ops.log.add",
        json!({"text": "The door code is 4711", "author": "Sara"}),
    )
    .await;
    let mut published = Vec::new();
    while let Ok(event) = events.try_recv() {
        published.push(event.topic.to_string());
    }
    assert!(
        published.contains(&"ops.log.changed".to_string()),
        "{published:?}"
    );
    rpc(app, "ops.log.delete", json!({"id": line["id"]})).await;
    let audit = rpc(app, "audit.search", json!({"action": "ops.log."})).await;
    let messages: Vec<&str> = audit["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        messages,
        [
            "Took a line out of the shift log",
            "Sara wrote a line in the shift log",
        ]
    );
    // Who took it out was not asked; who wrote it is known.
    let removed = &audit["entries"][0]["detail"];
    assert_eq!(
        (&removed["written_by"], &removed["by"]),
        (&json!("Sara"), &Value::Null)
    );
    assert!(
        !audit.to_string().contains("4711"),
        "a line can be taken back, and the trail cannot"
    );
    assert_eq!(
        app.rpc("ops.log.delete", json!({"id": line["id"]}))
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
}

#[tokio::test]
async fn a_long_log_is_read_page_by_page_with_nothing_left_out_or_told_twice() {
    let lab = lab(&["SW1"], With::nothing()).await;
    let app = &lab.app;
    let now = now_ms();
    // Ten lines in one minute, which is how a log of ten phones looks.
    for index in 0..25 {
        let at = now - (index / 10) * MINUTE;
        rpc(
            app,
            "ops.log.add",
            json!({"text": format!("line {index}"), "author": "Sara", "at": at}),
        )
        .await;
    }
    let mut seen = Vec::new();
    let mut cursor = Value::Null;
    loop {
        let page = rpc(app, "ops.log.list", json!({"limit": 7, "cursor": cursor})).await;
        assert!(texts(&page).len() <= 7);
        seen.extend(texts(&page));
        cursor = page["next_cursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    assert_eq!(seen.len(), 25);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 25, "{seen:?}");
    // Both ends of a shift: its first moment is in it, its last is the next one's.
    let listed = rpc(
        app,
        "ops.log.list",
        json!({"since": now - MINUTE, "until": now}),
    )
    .await;
    assert_eq!(texts(&listed).len(), 10);
}

#[tokio::test]
async fn one_answer_has_a_thousand_lines_at_most_and_says_where_the_next_begins() {
    let lab = lab(&["SW1"], With::nothing()).await;
    let app = &lab.app;
    let now = now_ms();
    for index in 0..1_001 {
        let line = json!({"text": format!("line {index}"), "author": "Sara", "at": now - index});
        rpc(app, "ops.log.add", line).await;
    }
    let first = rpc(app, "ops.log.list", json!({"limit": 1_000_000})).await;
    assert_eq!(texts(&first).len(), 1_000);
    let rest = rpc(
        app,
        "ops.log.list",
        json!({"limit": 1_000_000, "cursor": first["next_cursor"]}),
    )
    .await;
    assert_eq!(texts(&rest), ["line 1000"]);
    assert_eq!(rest["next_cursor"], Value::Null);

    // The handover of the shift has every one of them.
    let handover = rpc(app, "handover.generate", json!({"since": now - HOUR})).await;
    assert_eq!(handover["log"].as_array().unwrap().len(), 1_001);
}
