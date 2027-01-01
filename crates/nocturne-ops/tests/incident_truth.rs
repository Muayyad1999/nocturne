//! That an incident says what is true: when it happened and not when
//! somebody clicked, what is known and no more, one line for one act, and
//! nothing one of two people wrote is lost to the other.

mod common;

use common::{
    With, alert, audited, backdate, backup, change, fixture, hours_ago, lab, put_incident,
    reachability, resolved, rpc, take_alert,
};
use nocturne_app::App;
use nocturne_app::util::now_ms;
use nocturne_ops::model::{Entry, EntryKind, Incident, Provenance, State};
use nocturne_ops::refs::Ref;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;

fn texts(incident: &Value) -> Vec<String> {
    incident["timeline"]
        .as_array()
        .expect("a timeline")
        .iter()
        .map(|entry| entry["text"].as_str().unwrap_or_default().to_string())
        .collect()
}

fn holding<'a>(incident: &'a Value, text: &str) -> Vec<&'a Value> {
    incident["timeline"]
        .as_array()
        .expect("a timeline")
        .iter()
        .filter(|entry| entry["text"].as_str().unwrap_or_default().contains(text))
        .collect()
}

/// A device that has been there all day and is asked every minute.
fn watched(app: &App, device_id: &str, start: i64, pattern: &str) {
    backdate(app, device_id, start - 24 * 60 * MINUTE);
    reachability(app, device_id, start, pattern);
}

fn on_site(app: &App, device_id: &str, site: &str) {
    use nocturne_app::model::{Device, collections::DEVICES};
    let mut device: Device = app
        .store()
        .require(DEVICES, device_id, "device")
        .expect("the device");
    device.site = site.into();
    app.store()
        .put(DEVICES, device_id, &device)
        .expect("the device is stored");
}

/// `0` and `1` for so many minutes.
fn minutes(up: usize, down: usize, up_again: usize) -> String {
    "1".repeat(up) + &"0".repeat(down) + &"1".repeat(up_again)
}

// ------------------------------------------------------------ what it says

#[tokio::test]
async fn what_is_proposed_fits_what_is_known() {
    let lab = lab(&["ACC-SW1", "ACC-SW2", "FAR-SW1"], With::all()).await;
    let app = &lab.app;
    let (one, two, far) = (lab.id("ACC-SW1"), lab.id("ACC-SW2"), lab.id("FAR-SW1"));
    for (id, site) in [(&one, "HQ"), (&two, "HQ"), (&far, "Depot")] {
        on_site(app, id, site);
    }
    let start = now_ms() - 60 * MINUTE;
    watched(app, &one, start, &minutes(20, 40, 0));
    watched(app, &two, start, &minutes(60, 0, 0));
    watched(app, &far, start, &minutes(20, 40, 0));
    let went = start + 22 * MINUTE;
    fixture(app)
        .alerts
        .lock()
        .push(alert("a1", &one, "critical", went));

    // One access switch is no campus, and nothing says that it is.
    let proposed = rpc(app, "incidents.propose", json!({"alert_id": "a1"})).await;
    assert_eq!(proposed["severity"], "sev3", "{proposed:#}");
    assert_eq!(proposed["started_at"], json!(went));
    assert_eq!(proposed["device"]["name"], "ACC-SW1");
    assert_eq!(
        proposed["together"],
        json!([]),
        "a switch of another site that went down in the same minute is another trouble"
    );
    assert_eq!(
        proposed["why"],
        "One device. Nothing else stopped answering with it."
    );
    assert_eq!(proposed["already"], json!([]));

    // The other switch of the same site goes with it.
    app.store()
        .with(|conn| conn.execute("DELETE FROM samples", []))
        .unwrap();
    for id in [&one, &two, &far] {
        reachability(app, id, start, &minutes(20, 40, 0));
    }
    let proposed = rpc(app, "incidents.propose", json!({"alert_id": "a1"})).await;
    assert_eq!(proposed["severity"], "sev2", "{proposed:#}");
    assert_eq!(proposed["together"].as_array().unwrap().len(), 1);
    assert_eq!(proposed["together"][0]["name"], "ACC-SW2");
    assert_eq!(
        proposed["why"],
        "1 other device stopped answering in the same minutes."
    );

    // Opened with nothing said, it is what was proposed, and the other
    // switch is not added behind anybody's back: it is offered.
    let incident = rpc(app, "incidents.create", json!({"from_alert": "a1"})).await;
    assert_eq!(incident["severity"], "sev2");
    assert_eq!(incident["device_ids"], json!([one]));
    assert_eq!(incident["alerts"][0]["id"], "a1");
    let suggested = rpc(
        app,
        "incidents.suggest_links",
        json!({"id": incident["id"]}),
    )
    .await;
    assert_eq!(suggested["devices"][0]["name"], "ACC-SW2", "{suggested:#}");

    // Whoever comes second is told that it is open already.
    let again = rpc(app, "incidents.propose", json!({"alert_id": "a1"})).await;
    assert_eq!(again["already"][0]["id"], incident["id"]);

    // Each answer that cannot be given is one, and not a guess.
    let gone = app
        .rpc("incidents.propose", json!({"alert_id": "nothing"}))
        .await
        .unwrap_err();
    assert_eq!(gone.code, "not_found");
    fixture(app).fail("alerts.get");
    let broken = app
        .rpc("incidents.propose", json!({"alert_id": "a1"}))
        .await
        .unwrap_err();
    assert_eq!(broken.code, "unavailable");
}

#[tokio::test]
async fn an_alert_that_is_not_about_silence_takes_no_neighbour_with_it() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    on_site(app, &one, "HQ");
    on_site(app, &two, "HQ");
    let start = now_ms() - 60 * MINUTE;
    watched(app, &one, start, &minutes(60, 0, 0));
    watched(app, &two, start, &minutes(20, 40, 0));
    fixture(app)
        .alerts
        .lock()
        .push(alert("disk", &one, "low", start + 20 * MINUTE));
    let proposed = rpc(app, "incidents.propose", json!({"alert_id": "disk"})).await;
    assert_eq!(proposed["severity"], "sev4", "{proposed:#}");
    assert_eq!(proposed["together"], json!([]));
}

// ------------------------------------------------------------------- times

#[tokio::test]
async fn the_page_knows_by_itself_when_everything_answers_again() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let now = now_ms();
    let start = now - 60 * MINUTE;
    watched(app, &one, start, &minutes(10, 20, 30));
    watched(app, &two, start, &minutes(12, 48, 0));
    fixture(app)
        .alerts
        .lock()
        .push(alert("a1", &one, "critical", start + 12 * MINUTE));
    let incident = rpc(
        app,
        "incidents.create",
        json!({"from_alert": "a1", "device_ids": [two]}),
    )
    .await;
    let id = incident["id"].clone();

    let times = rpc(app, "incidents.times", json!({"id": id})).await;
    assert_eq!(times.get("over"), None, "{times:#}");
    assert_eq!(times["going_on"]["devices"][0]["name"], "SW2");
    assert_eq!(
        times["going_on"]["devices"][0]["at"],
        json!(start + 12 * MINUTE)
    );
    assert_eq!(times["going_on"]["alerts"][0]["id"], "a1");
    // What the records hold is offered, at the record's own millisecond.
    let moments: Vec<(i64, &str)> = times["moments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|moment| {
            (
                moment["at"].as_i64().unwrap(),
                moment["text"].as_str().unwrap(),
            )
        })
        .collect();
    assert!(
        moments.contains(&(start + 10 * MINUTE, "SW1 stopped answering")),
        "{moments:?}"
    );
    assert!(
        moments.contains(&(start + 30 * MINUTE, "SW1 answered again")),
        "{moments:?}"
    );

    // The other one answers too, but the alert is still there: not over.
    app.store()
        .with(|conn| conn.execute("DELETE FROM samples", []))
        .unwrap();
    reachability(app, &one, start, &minutes(10, 20, 30));
    reachability(app, &two, start, &minutes(12, 33, 15));
    let times = rpc(app, "incidents.times", json!({"id": id})).await;
    assert_eq!(times.get("over"), None, "{times:#}");
    assert_eq!(times["going_on"]["devices"], json!([]));

    // Everything it names is well: since the last of them was.
    fixture(app).alerts.lock()[0]["resolved_at"] = json!(start + 31 * MINUTE);
    let times = rpc(app, "incidents.times", json!({"id": id})).await;
    assert_eq!(
        times["over"],
        json!({"since": start + 45 * MINUTE, "devices": 2, "alerts": 1}),
        "{times:#}"
    );

    // A source that cannot be read is not "nothing is wrong".
    fixture(app).fail("alerts.get");
    let times = rpc(app, "incidents.times", json!({"id": id})).await;
    assert_eq!(times.get("over"), None, "{times:#}");
    assert_eq!(times["unavailable"][0]["section"], "alerts");
    fixture(app).failing.lock().clear();

    // Resolved with that moment: known by the record, not by a person.
    let out = rpc(
        app,
        "incidents.resolve",
        json!({"id": id, "root_cause": "Power.", "author": "Hasan", "at": start + 45 * MINUTE}),
    )
    .await;
    assert_eq!(out["resolved_at"], json!(start + 45 * MINUTE));
    assert_eq!(out["times"]["resolved"]["from"], "record");
    assert_eq!(out["times"]["resolved"]["what"], "SW2 answered again");
    let times = rpc(app, "incidents.times", json!({"id": id})).await;
    assert_eq!(times.get("over"), None, "it is over, and says so itself");
}

#[tokio::test]
async fn nothing_is_over_while_nobody_has_asked() {
    let lab = lab(&["SW1", "SW2", "CAM1"], With::all()).await;
    let app = &lab.app;
    let (one, two, camera) = (lab.id("SW1"), lab.id("SW2"), lab.id("CAM1"));
    let start = now_ms() - 60 * MINUTE;
    watched(app, &one, start, &minutes(10, 20, 30));
    // Its last answer is half an hour old: monitoring was switched off.
    watched(app, &two, start, &minutes(10, 15, 5));
    let incident = rpc(
        app,
        "incidents.create",
        json!({"title": "Closet 3", "started_at": start + 10 * MINUTE,
               "device_ids": [one, two, camera]}),
    )
    .await;
    let id = incident["id"].clone();
    let times = rpc(app, "incidents.times", json!({"id": id})).await;
    assert_eq!(times.get("over"), None, "{times:#}");
    assert_eq!(times["not_known"][0]["name"], "SW2");
    assert_eq!(times["unwatched"][0]["name"], "CAM1");

    // One nobody ever asks does not keep it open for ever; it is named.
    rpc(
        app,
        "incidents.update",
        json!({"id": id, "remove_device_ids": [two]}),
    )
    .await;
    let times = rpc(app, "incidents.times", json!({"id": id})).await;
    assert_eq!(times["over"]["since"], json!(start + 30 * MINUTE));
    assert_eq!(times["over"]["devices"], 1);
    assert_eq!(times["unwatched"][0]["name"], "CAM1");

    // And where nothing ever stopped there is nothing to be over.
    let quiet = rpc(
        app,
        "incidents.create",
        json!({"title": "Slow printing", "device_ids": [camera]}),
    )
    .await;
    let times = rpc(app, "incidents.times", json!({"id": quiet["id"]})).await;
    assert_eq!(times.get("over"), None, "{times:#}");
}

#[tokio::test]
async fn the_length_is_worked_out_from_when_it_happened_and_the_review_says_who_said_so() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let started = hours_ago(3);
    fixture(app)
        .alerts
        .lock()
        .push(alert("a1", &one, "critical", started));
    let incident = rpc(
        app,
        "incidents.create",
        json!({"from_alert": "a1", "author": "Hasan"}),
    )
    .await;
    let id = incident["id"].clone();
    assert_eq!(incident["times"]["started"]["from"], "record");

    // "The power came back at 04:21", said two hours later.
    let back = started + 15 * MINUTE + 57_000;
    let before = now_ms();
    let out = rpc(
        app,
        "incidents.resolve",
        json!({"id": id, "root_cause": "Mains failure.", "author": "Hasan", "at": back}),
    )
    .await;
    assert_eq!(out["resolved_at"], json!(back));
    assert_eq!(out["times"]["resolved"]["from"], "typed");
    assert_eq!(out["times"]["resolved"]["by"], "Hasan");
    let line = holding(&out, "Resolved");
    assert_eq!(line.len(), 1, "{:?}", texts(&out));
    assert_eq!(line[0]["ts"], json!(back), "it stands where it happened");
    assert!(
        line[0]["source"]["gathered_at"].as_i64().unwrap() >= before,
        "and says when it was written down"
    );

    let review = rpc(
        app,
        "incidents.export",
        json!({"id": id, "format": "markdown", "utc_offset_minutes": 0}),
    )
    .await;
    let review = review["content"].as_str().unwrap();
    assert!(review.contains("**Duration:** 15 min 57 s"), "{review}");
    assert!(review.contains("(typed by Hasan)"), "{review}");
    assert!(
        review.contains(&format!("(when “{one} is not answering” was raised)")),
        "{review}"
    );

    // Afterwards it turns out to have been earlier.
    let earlier = back - 5 * MINUTE;
    let out = rpc(
        app,
        "incidents.update",
        json!({"id": id, "resolved_at": earlier, "author": "Mehmet"}),
    )
    .await;
    assert_eq!(out["resolved_at"], json!(earlier));
    assert_eq!(out["mitigated_at"], json!(earlier), "nobody ever said one");
    assert_eq!(holding(&out, "Resolved")[0]["ts"], json!(earlier));
    let line = holding(&out, "The end was corrected: 5 min earlier");
    assert_eq!(line.len(), 1, "{:?}", texts(&out));
    assert_eq!(line[0]["author"], "Mehmet");
    let trail = rpc(
        app,
        "audit.search",
        json!({"action": "incidents.update", "limit": 1}),
    )
    .await;
    assert_eq!(
        trail["entries"][0]["detail"]["times"],
        json!({"resolved_at": {"from": back, "to": earlier}})
    );

    // What cannot be is refused, with the two times that are in each other's
    // way, and nothing has moved.
    let refused = app
        .rpc(
            "incidents.update",
            json!({"id": id, "resolved_at": started - MINUTE}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, "invalid");
    let details = refused.details.unwrap();
    assert_eq!(
        (&details["limit"], &details["earlier"], &details["later"]),
        (&json!("order"), &json!("started"), &json!("resolved"))
    );
    let read = rpc(app, "incidents.get", json!({"id": id})).await;
    assert_eq!(read["resolved_at"], json!(earlier));
    assert_eq!(
        app.rpc(
            "incidents.create",
            json!({"title": "Tomorrow", "started_at": now_ms() + 3_600_000})
        )
        .await
        .unwrap_err()
        .code,
        "invalid"
    );

    // Reopened, it has no end, and says nothing of one.
    let back = rpc(
        app,
        "incidents.reopen",
        json!({"id": id, "why": "the power is gone again", "author": "Hasan"}),
    )
    .await;
    assert_eq!(back["resolved_at"], Value::Null);
    assert_eq!(back["times"].get("resolved"), None);
    assert_eq!(back["times"]["started"]["from"], "record");
}

#[tokio::test]
async fn an_end_that_is_written_down_in_the_next_shift_is_told_in_it() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let incident = rpc(
        app,
        "incidents.create",
        json!({"title": "Closet 3 dark", "started_at": now - 120 * MINUTE,
               "device_ids": [lab.id("SW1")]}),
    )
    .await;
    // It was over before the shift began, and nobody had said so.
    rpc(
        app,
        "incidents.resolve",
        json!({"id": incident["id"], "root_cause": "A fuse.", "at": now - 90 * MINUTE}),
    )
    .await;
    let resolved_in =
        |handover: &Value| handover["incidents"]["resolved"].as_array().unwrap().len();
    let after = rpc(
        app,
        "handover.generate",
        json!({"since": now - 60 * MINUTE}),
    )
    .await;
    assert_eq!(resolved_in(&after), 1, "{}", after["incidents"]);
    // The shift it happened in has it too, and one in between does not.
    let of = |since: i64, until: i64| json!({"since": now - since * MINUTE, "until": now - until * MINUTE});
    assert_eq!(
        resolved_in(&rpc(app, "handover.generate", of(150, 80)).await),
        1
    );
    assert_eq!(
        resolved_in(&rpc(app, "handover.generate", of(80, 60)).await),
        0
    );
}

// ------------------------------------------------------- one line, one act

#[tokio::test]
async fn one_act_is_one_line_and_what_was_written_with_it_is_in_it() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let started = hours_ago(2);
    fixture(app)
        .alerts
        .lock()
        .push(alert("a1", &one, "critical", started));
    fixture(app).changes.lock().push(change(
        "c1",
        "Shut Gi0/3",
        "applied",
        &one,
        started + 2 * MINUTE,
        started + 6 * MINUTE,
    ));
    take_alert(
        app,
        "a1",
        started + 3 * MINUTE,
        "power is out, rang the site",
    );
    // Taken over by somebody else: the alert keeps the last note, the
    // incident has both.
    take_alert(app, "a1", started + 9 * MINUTE, "driving there");
    for (at, action) in [
        (started + 2 * MINUTE, "changes.create"),
        (started + 3 * MINUTE, "changes.approve"),
        (started + 5 * MINUTE, "changes.apply"),
    ] {
        audited(
            app,
            at,
            action,
            Some(&one),
            "the trail's own words for it",
            json!({"change_id": "c1"}),
        );
    }
    let incident = rpc(
        app,
        "incidents.create",
        json!({"from_alert": "a1", "change_ids": ["c1"]}),
    )
    .await;
    let taken = holding(&incident, "taken");
    assert_eq!(taken.len(), 2, "{:#?}", texts(&incident));
    assert!(
        taken[0]["text"]
            .as_str()
            .unwrap()
            .ends_with(": power is out, rang the site")
    );
    assert!(
        taken[1]["text"]
            .as_str()
            .unwrap()
            .ends_with(": driving there")
    );
    assert_eq!(taken[0]["ts"], json!(started + 3 * MINUTE));
    assert!(holding(&incident, "Acknowledged the alert").is_empty());
    assert!(
        holding(&incident, "the trail's own words").is_empty(),
        "the change tells it: {:#?}",
        texts(&incident)
    );
    // A change that is not linked has only the trail, and keeps it.
    audited(
        app,
        started + 20 * MINUTE,
        "changes.apply",
        Some(&one),
        "Applied another change",
        json!({"change_id": "c2"}),
    );

    // Ended by hand, with a word about why.
    {
        let fixture = fixture(app);
        let mut alerts = fixture.alerts.lock();
        alerts[0]["resolved_at"] = json!(started + 30 * MINUTE);
        alerts[0]["state"] = json!("resolved");
    }
    audited(
        app,
        started + 30 * MINUTE + 12,
        "alert.resolve",
        Some(&one),
        "Resolved the alert by hand",
        json!({"alert_id": "a1", "note": "the switch was swapped"}),
    );
    let synced = rpc(app, "incidents.sync", json!({"id": incident["id"]})).await;
    let ended = holding(&synced, "by hand");
    assert_eq!(ended.len(), 1, "{:#?}", texts(&synced));
    assert!(
        ended[0]["text"]
            .as_str()
            .unwrap()
            .ends_with(": the switch was swapped")
    );
    assert_eq!(holding(&synced, "Applied another change").len(), 1);

    // No line holds an id, and every one still says what it is about.
    for entry in synced["timeline"].as_array().unwrap() {
        let text = entry["text"].as_str().unwrap();
        for id in ["`a1`", "`c1`", synced["id"].as_str().unwrap()] {
            assert!(!text.contains(id), "{text}");
        }
    }
    assert_eq!(
        synced["alerts"],
        json!([{"id": "a1", "title": format!("{one} is not answering")}])
    );
    assert_eq!(
        synced["changes"],
        json!([{"id": "c1", "title": "Shut Gi0/3"}])
    );

    // The alert is deleted: the page still has its name, and says so with it.
    fixture(app).alerts.lock().clear();
    let gone = rpc(app, "incidents.sync", json!({"id": incident["id"]})).await;
    assert_eq!(gone["alerts"][0]["title"], synced["alerts"][0]["title"]);
    let gap = holding(&gone, "no longer has it");
    assert!(
        gap[0]["text"]
            .as_str()
            .unwrap()
            .starts_with(&format!("The alert “{one} is not answering” is linked")),
        "{gap:?}"
    );
}

/// As the version before this one stored it: the alert's own line without
/// the note, and the trail's beside it.
#[tokio::test]
async fn an_incident_of_the_version_before_is_read_with_one_line_for_one_act() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let started = hours_ago(2);
    let acked = started + 3 * MINUTE;
    fixture(app).alerts.lock().push(resolved(
        alert("a1", &one, "critical", started),
        acked,
        started + 10 * MINUTE,
    ));
    let entry = |id: &str, kind, ts, text: &str, from: &str, evidence: &str| Entry {
        id: id.into(),
        ts,
        kind,
        text: text.into(),
        reference: Some(Ref::new("alert", "a1")),
        author: String::new(),
        source: Provenance::read(from, evidence, started + 20 * MINUTE),
    };
    let stored = Incident {
        id: "old".into(),
        title: "Closet 3".into(),
        state: State::Resolved,
        started_at: started,
        mitigated_at: Some(started + 40 * MINUTE),
        resolved_at: Some(started + 40 * MINUTE),
        device_ids: vec![one.clone()],
        alert_ids: vec!["a1".into()],
        timeline: vec![
            entry(
                "alert:a1:acknowledged",
                EntryKind::Alert,
                acked,
                "Alert acknowledged: SW1 is down",
                "alerts.get",
                "alert `a1`: acked_at",
            ),
            entry(
                "audit:7",
                EntryKind::Log,
                acked + 2,
                "Acknowledged the alert `SW1 is down` (SW1)",
                "store.logs",
                "audit entry 7 (`alert.ack`)",
            ),
        ],
        ..Incident::default()
    };
    put_incident(app, &stored);
    let read = rpc(app, "incidents.get", json!({"id": "old"})).await;
    assert_eq!(texts(&read), ["Alert acknowledged: SW1 is down"]);
    // It never kept what its alert is called, or how its times were set.
    assert_eq!(
        read["alerts"][0]["title"],
        json!(format!("{one} is not answering"))
    );
    assert_eq!(read["times"], json!({}));

    // Read again with the trail there, the line has who and what was said.
    audited(
        app,
        acked + 2,
        "alert.ack",
        Some(&one),
        "Acknowledged the alert `SW1 is down`",
        json!({"alert_id": "a1", "note": "rang the site", "author": "Hasan"}),
    );
    let synced = rpc(app, "incidents.sync", json!({"id": "old"})).await;
    let taken = holding(&synced, "rang the site");
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0]["author"], "Hasan");
    assert!(holding(&synced, "acknowledged").is_empty());

    // Its end was a click, and can be put right.
    let out = rpc(
        app,
        "incidents.update",
        json!({"id": "old", "resolved_at": started + 10 * MINUTE}),
    )
    .await;
    assert_eq!(out["times"]["resolved"]["from"], "record");
    assert_eq!(out["mitigated_at"], json!(started + 10 * MINUTE));
}

#[tokio::test]
async fn a_device_that_was_added_by_mistake_takes_its_lines_with_it() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    backup(app, &one, "hostname SW1\n", "scheduled");
    backup(app, &two, "hostname SW2\n", "scheduled");
    let incident = rpc(
        app,
        "incidents.create",
        json!({"title": "Closet 3", "started_at": hours_ago(1), "device_ids": [one]}),
    )
    .await;
    let id = incident["id"].clone();
    let before = texts(&incident);
    let wider = rpc(
        app,
        "incidents.link",
        json!({"id": id, "device_ids": [two], "author": "mo"}),
    )
    .await;
    assert_eq!(wider["linked"], json!(["SW2"]));
    assert_eq!(holding(&wider, "configuration of SW2").len(), 1);
    let back = rpc(
        app,
        "incidents.update",
        json!({"id": id, "remove_device_ids": [two], "author": "mo"}),
    )
    .await;
    assert_eq!(texts(&back), before);
    assert_eq!(back["device_ids"], json!([one]));
}

// -------------------------------------------------------------- two people

#[tokio::test]
async fn two_people_in_one_incident_lose_nothing() {
    let lab = lab(&["SW1"], With::nothing()).await;
    let app = &lab.app;
    let incident = rpc(app, "incidents.create", json!({"title": "Closet 3"})).await;
    let id = incident["id"].clone();
    let seen = incident["updated_at"].clone();

    // Both have the page open. Each writes into a field of their own.
    let hasan = rpc(
        app,
        "incidents.update",
        json!({"id": id, "seen_at": seen, "author": "Hasan", "impact": "The warehouse."}),
    )
    .await;
    assert!(hasan["updated_at"].as_i64() > seen.as_i64());
    let mehmet = rpc(
        app,
        "incidents.update",
        json!({"id": id, "seen_at": seen, "author": "Mehmet", "summary": "No power."}),
    )
    .await;
    assert_eq!(mehmet["impact"], "The warehouse.");
    assert_eq!(mehmet["summary"], "No power.");

    // Now into the same one: refused, with what the other wrote and who.
    let refused = app
        .rpc(
            "incidents.update",
            json!({"id": id, "seen_at": seen, "author": "Mehmet", "impact": "Nobody."}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, "conflict");
    let details = refused.details.unwrap();
    assert_eq!(details["fields"], json!(["impact"]));
    assert_eq!(details["incident"]["impact"], "The warehouse.");
    assert_eq!(details["incident"]["written"]["impact"]["by"], "Hasan");
    let read = rpc(app, "incidents.get", json!({"id": id})).await;
    assert_eq!(read["impact"], "The warehouse.");

    // Having seen it, they write it together.
    let both = rpc(
        app,
        "incidents.update",
        json!({"id": id, "seen_at": details["incident"]["updated_at"], "author": "Mehmet",
               "impact": "The warehouse. Nobody was there."}),
    )
    .await;
    assert_eq!(both["impact"], "The warehouse. Nobody was there.");
    // The same words again, from an old page, are nobody's loss.
    rpc(
        app,
        "incidents.update",
        json!({"id": id, "seen_at": seen, "impact": "The warehouse. Nobody was there."}),
    )
    .await;

    // Two follow-ups at the same time are two follow-ups.
    for (who, text) in [("Hasan", "a second feed"), ("Mehmet", "label the breaker")] {
        rpc(
            app,
            "incidents.update",
            json!({"id": id, "seen_at": seen, "author": who,
                   "follow_up": {"text": text, "done": false}}),
        )
        .await;
    }
    let ticked = rpc(
        app,
        "incidents.update",
        json!({"id": id, "seen_at": seen, "follow_up": {"text": "a second feed", "done": true}}),
    )
    .await;
    assert_eq!(
        ticked["follow_ups"],
        json!([{"text": "a second feed", "done": true},
               {"text": "label the breaker", "done": false}])
    );

    // Both resolve it: the second is told, and the first cause stands.
    let now = read["updated_at"].clone();
    rpc(
        app,
        "incidents.resolve",
        json!({"id": id, "seen_at": now, "author": "Hasan", "root_cause": "A fuse."}),
    )
    .await;
    let refused = app
        .rpc(
            "incidents.resolve",
            json!({"id": id, "seen_at": now, "author": "Mehmet", "root_cause": "The mains."}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, "conflict");
    let details = refused.details.unwrap();
    assert_eq!(details["incident"]["root_cause"], "A fuse.");
    assert_eq!(details["incident"]["state"], "resolved");
}

#[tokio::test]
async fn two_who_take_it_at_the_same_time_both_know_who_has_it() {
    let lab = lab(&["SW1"], With::nothing()).await;
    let app = &lab.app;
    let incident = rpc(app, "incidents.create", json!({"title": "Closet 3"})).await;
    let (id, seen) = (incident["id"].clone(), incident["updated_at"].clone());
    let take = |who: &'static str, seen: Value| {
        let id = id.clone();
        async move {
            app.rpc(
                "incidents.assign",
                json!({"id": id, "to": who, "author": who, "seen_at": seen}),
            )
            .await
        }
    };
    let taken = take("Hasan", seen.clone()).await.unwrap();
    assert_eq!(taken["assignee"], "Hasan");
    assert_eq!(taken["acked_by"], "Hasan", "taking it is looking at it");
    assert_eq!(
        texts(&taken)
            .iter()
            .filter(|text| text.contains("Hasan"))
            .collect::<Vec<_>>(),
        ["Taken by Hasan"],
        "one act, one line"
    );
    let refused = take("Mehmet", seen).await.unwrap_err();
    assert_eq!(refused.code, "conflict");
    let details = refused.details.unwrap();
    assert_eq!(details["fields"], json!(["assignee"]));
    assert_eq!(details["incident"]["assignee"], "Hasan");
    let over = take("Mehmet", details["incident"]["updated_at"].clone())
        .await
        .unwrap();
    assert_eq!(over["assignee"], "Mehmet");
    assert!(texts(&over).contains(&"Taken by Mehmet, from Hasan".to_string()));
}

#[tokio::test]
async fn a_resolved_incident_has_nothing_left_to_acknowledge() {
    let lab = lab(&["SW1"], With::nothing()).await;
    let app = &lab.app;
    let incident = rpc(app, "incidents.create", json!({"title": "Closet 3"})).await;
    let id = incident["id"].clone();
    rpc(
        app,
        "incidents.resolve",
        json!({"id": id, "root_cause": "A fuse."}),
    )
    .await;
    let refused = app
        .rpc("incidents.acknowledge", json!({"id": id, "author": "mo"}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "conflict");
    // Given to somebody afterwards, for what is left to do: that is not
    // somebody looking at it while it was broken.
    let given = rpc(
        app,
        "incidents.assign",
        json!({"id": id, "to": "mo", "author": "mo"}),
    )
    .await;
    assert_eq!(given["assignee"], "mo");
    assert_eq!(given["acked_at"], Value::Null);
}
