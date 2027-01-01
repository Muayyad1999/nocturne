use std::time::Duration;

use nocturne_drivers::model::Kind;
use nocturne_video::camera::Fault;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use tokio::time::timeout;

use super::*;
use crate::collect;
use crate::stream::testkit::*;

fn wrong(number: u32) -> Value {
    json!({"username": NAME, "password": format!("not this {number}")})
}

/// A device of this make that locks the address after so many wrong tries,
/// and one login in the vault that it takes.
async fn guarded(after: u32, profile: &str) -> (App, Fake, Device, String) {
    let app = app();
    let fake = Fake::start(Ways {
        lock_after: Some(after),
        ..Ways::default()
    })
    .await;
    let login = credential(&app, "cameras", PASSWORD).await;
    let device = device(&app, "gate", profile, Some(&login)).await;
    (app, fake, device, login)
}

/// The same make, and one that calls all its devices alike, as many do. No
/// login, and a lock after three.
async fn all_called_alike() -> (App, Fake, Device) {
    let app = app();
    let fake = Fake::start(Ways {
        realm: "DVR",
        lock_after: Some(3),
        ..Ways::default()
    })
    .await;
    let login = credential(&app, "cameras", PASSWORD).await;
    let gate = device(&app, "gate", "uniview_camera", Some(&login)).await;
    (app, fake, gate)
}

/// One more camera at the address of every device here, with what is different.
async fn at(app: &App, name: &str, more: Value) -> Device {
    let list = app.rpc("credentials.list", json!({})).await.unwrap();
    let mut params = json!({
        "name": name, "address": "127.0.0.1", "profile": "uniview_camera",
        "credential_id": list[0]["id"], "transport": "none",
    });
    for (key, value) in more.as_object().unwrap() {
        params[key] = value.clone();
    }
    let made = app.rpc("devices.create", params).await.unwrap();
    inventory::get(app, made["id"].as_str().unwrap()).unwrap()
}

async fn worked_once(app: &App, fake: &Fake, device: &Device) {
    let tried = by_hand(app, fake, device, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "worked", "{tried}");
}

/// Every connection was closed for having nothing to do, and the next question
/// begins anew.
fn a_minute_later(app: &App, device: &Device) {
    crate::stream::forget_device(app, &device.id);
}

#[tokio::test]
async fn one_refused_login_stops_every_automatic_question_on_every_protocol() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    let mut events = app.subscribe();

    // Somebody changed the password at the camera.
    fake.camera().misbehave(&[Fault::Refuses]);
    a_minute_later(&app, &device);
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_refused", "{err:?}");
    assert_eq!(fake.wrong_tries(), 1);

    for _ in 0..3 {
        let err = poll(&app, &fake, &device, &login).await.err().unwrap();
        assert_eq!(reason(&err), "login_stopped");
        let err = watch(&app, &fake, &device, &login, By::Itself)
            .await
            .err()
            .unwrap();
        assert_eq!(reason(&err), "login_stopped");
        let err = standard(&app, &fake, &device, &login, By::Itself)
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "login_stopped");
    }
    assert_eq!(fake.wrong_tries(), 1, "one refusal, and not one a protocol");

    let now = state_of(&app, &device).await;
    assert_eq!(
        (&now["word"], &now["stopped"], &now["tries"]),
        (&json!("refused_or_locked"), &json!(true), &json!(1)),
        "{now}"
    );
    let told: Vec<Value> = std::iter::from_fn(|| events.try_recv().ok())
        .filter(|event| event.topic == "logins.changed")
        .map(|event| event.payload.clone())
        .collect();
    assert_eq!(
        told,
        [json!({"device_id": device.id, "list": "device", "word": "refused_or_locked"})]
    );
    let audit = app
        .rpc("audit.list", json!({"text": "login.refused"}))
        .await
        .unwrap();
    assert_eq!(audit["entries"].as_array().unwrap().len(), 1, "{audit}");
}

/// A person who is moving the camera is not stopped by the first refusal: the
/// stop of a movement must go out. The second one stops that as well.
#[tokio::test]
async fn a_person_at_the_device_is_stopped_by_the_second_refusal() {
    let (app, fake, device, login) = guarded(9, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    lock_was_read(&app, &device.id, lock(9, None)).unwrap();
    fake.camera().misbehave(&[Fault::Refuses]);
    a_minute_later(&app, &device);
    for expected in ["login_refused", "login_refused", "login_stopped"] {
        let err = ask(&app, &fake, &device, &login, By::Using, Lane::Now)
            .await
            .err()
            .unwrap();
        assert_eq!(reason(&err), expected);
    }
    assert_eq!(fake.wrong_tries(), 2);
}

/// Dahua keeps a list of accounts for the open standard beside that of its
/// page, and it gets forgotten when the password of the page is changed.
#[tokio::test]
async fn a_list_of_its_own_stops_its_own_way_only() {
    let (app, fake, device, login) = guarded(5, "dahua_camera").await;
    fake.says("type=X1\r\n");
    worked_once(&app, &fake, &device).await;
    let way = json!({"way": "onvif"});
    fake.camera().misbehave(&[Fault::Refuses]);
    let tried = by_hand(&app, &fake, &device, way).await.unwrap();
    assert_eq!(tried["ended"], "refused", "{tried}");
    fake.camera().misbehave(&[]);

    let err = standard(&app, &fake, &device, &login, By::Itself)
        .await
        .unwrap_err();
    assert_eq!(reason(&err), "login_stopped");
    poll(&app, &fake, &device, &login)
        .await
        .expect("the page goes on");
    watch(&app, &fake, &device, &login, By::Itself)
        .await
        .expect("and the pictures do");
    let rows = app
        .rpc("logins.state", json!({"device_ids": [device.id]}))
        .await
        .unwrap();
    let words: Vec<(&Value, &Value)> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (&row["list"], &row["word"]))
        .collect();
    assert_eq!(
        words,
        [
            (&json!("device"), &json!("worked")),
            (&json!("onvif"), &json!("refused_or_locked")),
        ]
    );
}

fn lock(tries: u32, forgets_s: Option<u32>) -> Lock {
    Lock {
        enabled: true,
        tries: Some(tries),
        minutes: Some(5),
        forgets_s,
        read_at: now_ms(),
    }
}

#[tokio::test]
async fn the_third_try_is_never_sent_until_the_lock_was_read() {
    let (app, fake, device, _) = guarded(3, "uniview_camera").await;
    for number in 0..2 {
        let tried = by_hand(&app, &fake, &device, wrong(number)).await.unwrap();
        assert_eq!(tried["ended"], "refused");
    }
    let before = fake.signed();
    for number in 2..5 {
        let err = by_hand(&app, &fake, &device, wrong(number))
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "login_count", "{err:?}");
        assert!(err.message.contains("3 are assumed"), "{}", err.message);
        let until = err.details.unwrap()["until"].as_i64().unwrap() - now_ms();
        assert!((29 * 60_000..=30 * 60_000).contains(&until), "{until}");
    }
    assert_eq!((fake.signed(), fake.wrong_tries()), (before, 2));
    // Also over the other ways in, and with the right login of the vault,
    // which nobody knows to be right.
    for way in ["rtsp", "onvif", "web"] {
        let err = by_hand(&app, &fake, &device, json!({"way": way}))
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "login_count", "{way}");
    }
    let now = state_of(&app, &device).await;
    assert_eq!(
        (&now["may_try"], &now["tries_left"]),
        (&json!(false), &json!(null))
    );
    assert_eq!(
        (&now["limit"], &now["lock_from"]),
        (&json!(3), &json!("assumed"))
    );
}

#[tokio::test]
async fn once_it_was_read_the_last_try_is_never_sent() {
    let (app, fake, device, _) = guarded(5, "uniview_camera").await;
    lock_was_read(&app, &device.id, lock(5, None)).unwrap();
    for number in 0..4 {
        by_hand(&app, &fake, &device, wrong(number)).await.unwrap();
    }
    let err = by_hand(&app, &fake, &device, wrong(4)).await.unwrap_err();
    assert_eq!(reason(&err), "login_count");
    assert!(err.message.contains("it locks after 5"), "{}", err.message);
    assert_eq!(fake.wrong_tries(), 4);
    let now = state_of(&app, &device).await;
    assert_eq!(
        (&now["tries_left"], &now["lock_from"]),
        (&json!(1), &json!("device"))
    );
}

/// It may be set to lock at the second one.
#[tokio::test]
async fn a_lock_of_two_leaves_one_try() {
    let (app, fake, device, _) = guarded(2, "uniview_camera").await;
    lock_was_read(&app, &device.id, lock(2, None)).unwrap();
    by_hand(&app, &fake, &device, wrong(0)).await.unwrap();
    let err = by_hand(&app, &fake, &device, wrong(1)).await.unwrap_err();
    assert_eq!(reason(&err), "login_count");
    assert_eq!(fake.wrong_tries(), 1);
}

/// The camera of a house where the recorder has the password, and somebody
/// tries others here: one try is left for the one that works.
#[tokio::test]
async fn a_login_that_works_keeps_one_try_for_itself() {
    let (app, fake, device, login) = guarded(3, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    by_hand(&app, &fake, &device, wrong(0)).await.unwrap();
    let err = by_hand(&app, &fake, &device, wrong(1)).await.unwrap_err();
    assert_eq!(reason(&err), "login_count");
    assert!(err.message.contains("kept for the login that works"));
    poll(&app, &fake, &device, &login).await.unwrap();
}

/// Ten screens, ten pollers and a program that was started twice: what is sent
/// at the same moment is counted before it is answered.
#[tokio::test]
async fn tries_at_the_same_moment_cannot_go_past_the_count() {
    // In clear, so that one port answers all three ways.
    let app = app();
    let fake = Fake::start(Ways {
        tls: false,
        lock_after: Some(3),
        ..Ways::default()
    })
    .await;
    let device = device(&app, "gate", "uniview_camera", None).await;
    fake.takes(Duration::from_millis(50));
    let all = (0..10).map(|number| {
        let (app, fake, device) = (app.clone(), fake.clone(), device.clone());
        let way = ["web", "rtsp", "onvif"][number as usize % 3];
        let mut with = wrong(number);
        with["way"] = json!(way);
        with["http"] = json!(way != "rtsp");
        tokio::spawn(async move { by_hand(&app, &fake, &device, with).await })
    });
    let mut refused = 0;
    for ended in futures::future::join_all(all).await {
        match ended.unwrap() {
            Ok(tried) => {
                assert_eq!(tried["ended"], "refused");
                refused += 1;
            }
            Err(err) => assert_eq!(reason(&err), "login_count", "{err:?}"),
        }
    }
    assert_eq!((refused, fake.wrong_tries()), (2, 2));
}

/// The vault was given a wrong password, and six questions were waiting in
/// the lane when the first was refused.
#[tokio::test]
async fn a_question_that_waited_is_judged_again_when_its_turn_comes() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.camera().misbehave(&[Fault::Refuses]);
    a_minute_later(&app, &device);
    let all = (0..6).map(|_| poll(&app, &fake, &device, &login));
    let reasons: Vec<String> = futures::future::join_all(all)
        .await
        .into_iter()
        .map(|ended| reason(&ended.err().unwrap()).to_string())
        .collect();
    assert_eq!(reasons.iter().filter(|r| *r == "login_refused").count(), 1);
    assert_eq!(reasons.iter().filter(|r| *r == "login_stopped").count(), 5);
    assert_eq!(fake.wrong_tries(), 1);
}

#[tokio::test]
async fn forgetting_lifts_the_stop_and_not_the_count() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.camera().misbehave(&[Fault::Refuses]);
    a_minute_later(&app, &device);
    poll(&app, &fake, &device, &login).await.err().unwrap();
    let rows = app
        .rpc("logins.forget", json!({"device_id": device.id}))
        .await
        .unwrap();
    assert_eq!(
        (&rows[0]["stopped"], &rows[0]["tries"]),
        (&json!(false), &json!(1)),
        "{rows}"
    );
    // It may be tried again, and the count goes on from where it was.
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_refused");
    for _ in 0..3 {
        app.rpc("logins.forget", json!({"device_id": device.id}))
            .await
            .unwrap();
        let err = poll(&app, &fake, &device, &login).await.err().unwrap();
        assert_eq!(reason(&err), "login_count");
    }
    assert_eq!(fake.wrong_tries(), 2);
}

/// What counts for half an hour needs nobody to say that it was unlocked; what
/// counts for ever does.
#[tokio::test]
async fn only_a_count_that_never_ends_can_be_called_unlocked() {
    let (app, fake, device, _) = guarded(3, "uniview_camera").await;
    by_hand(&app, &fake, &device, wrong(0)).await.unwrap();
    let unlocked = json!({"device_id": device.id, "unlocked": true});
    let err = app
        .rpc("logins.forget", unlocked.clone())
        .await
        .unwrap_err();
    assert_eq!(err.code, "conflict");

    lock_was_read(&app, &device.id, lock(3, Some(0))).unwrap();
    by_hand(&app, &fake, &device, wrong(1)).await.unwrap();
    let err = by_hand(&app, &fake, &device, wrong(2)).await.unwrap_err();
    assert!(err.message.contains("never forgets"), "{}", err.message);
    let now = state_of(&app, &device).await;
    assert_eq!(
        (&now["may_try"], &now["again_at"]),
        (&json!(false), &json!(null))
    );
    let rows = app.rpc("logins.forget", unlocked).await.unwrap();
    assert_eq!(rows[0]["tries"], 0, "{rows}");
}

#[tokio::test]
async fn not_allowed_for_this_account_is_no_refusal() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.does(Does::Forbids);
    for _ in 0..4 {
        let said = poll(&app, &fake, &device, &login).await.unwrap();
        assert_eq!(
            said.heard.outcome,
            nocturne_drivers::web::Outcome::NotAllowed
        );
    }
    let now = state_of(&app, &device).await;
    assert_eq!(
        (&now["word"], &now["stopped"], &now["tries"]),
        (&json!("worked"), &json!(false), &json!(0))
    );
    let tried = by_hand(&app, &fake, &device, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "not_allowed");
}

/// Some lock without a word and answer 403 from then on, and some say 403 to a
/// wrong password.
#[tokio::test]
async fn forbidden_to_a_login_that_never_worked_counts_as_a_refusal() {
    let (app, fake, device, _) = guarded(5, "uniview_camera").await;
    fake.does(Does::Forbids);
    for _ in 0..2 {
        let tried = by_hand(&app, &fake, &device, json!({})).await.unwrap();
        assert_eq!(tried["ended"], "refused", "{tried}");
    }
    let err = by_hand(&app, &fake, &device, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "login_count");
    let now = state_of(&app, &device).await;
    assert_eq!((&now["stopped"], &now["tries"]), (&json!(true), &json!(2)));
}

#[tokio::test]
async fn a_used_challenge_is_no_refusal() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    // Every nonce is good for one request, and it does not say so.
    fake.camera().misbehave(&[Fault::UsedUpNonce]);
    for _ in 0..4 {
        poll(&app, &fake, &device, &login).await.unwrap();
    }
    watch(&app, &fake, &device, &login, By::Itself)
        .await
        .unwrap();
    let now = state_of(&app, &device).await;
    assert_eq!((&now["word"], &now["tries"]), (&json!("worked"), &json!(0)));
}

/// Somebody changed the password in the middle of a reading. The first no may
/// mean the nonce, so it takes two to know, and the device counted two.
#[tokio::test]
async fn a_no_that_may_mean_the_nonce_counts_like_every_other() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.camera().misbehave(&[Fault::Refuses]);
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_refused");
    assert_eq!(fake.wrong_tries(), 2);
    assert_eq!(state_of(&app, &device).await["tries"], 2);
}

/// One wrong try was made before, and two more would be the lock: nothing is
/// asked with the nonce of an earlier question then.
#[tokio::test]
async fn near_the_lock_no_question_can_cost_two_tries() {
    let (app, fake, device, login) = guarded(3, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    by_hand(&app, &fake, &device, wrong(0)).await.unwrap();
    poll(&app, &fake, &device, &login).await.unwrap();
    fake.camera().misbehave(&[Fault::Refuses]);
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_refused");
    assert_eq!(fake.wrong_tries(), 1, "the right one wiped out the first");
    assert_eq!(
        state_of(&app, &device).await["tries"],
        2,
        "we do not rely on that"
    );
}

/// Some answer 200 and say inside that the login is wrong.
#[tokio::test]
async fn a_refusal_inside_an_answer_that_says_well_done_is_one() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.does(Does::RefusesInside);
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_refused");
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_stopped");
}

/// It hung up on a signed question: whether it was a wrong try nobody knows,
/// so it is taken for one until this login works.
#[tokio::test]
async fn a_try_without_an_answer_counts_until_the_login_works() {
    let (app, fake, device, _) = guarded(5, "uniview_camera").await;
    fake.does(Does::HangsUp);
    for _ in 0..2 {
        let err = by_hand(&app, &fake, &device, json!({})).await.unwrap_err();
        assert_eq!(reason(&err), "no_answer", "{err:?}");
    }
    let err = by_hand(&app, &fake, &device, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "login_count");
    assert_eq!(state_of(&app, &device).await["tries"], 2);
    // Both are in the record, and the one that was not made is not.
    let audit = app
        .rpc("audit.list", json!({"text": "login.try"}))
        .await
        .unwrap();
    let unanswered = audit["entries"].as_array().unwrap().iter();
    let unanswered = unanswered.filter(|entry| entry.to_string().contains("no usable answer"));
    assert_eq!(unanswered.count(), 2, "{audit}");

    // It was the line: with room for one more, all three are forgiven.
    lock_was_read(&app, &device.id, lock(5, None)).unwrap();
    fake.does(Does::Answers);
    worked_once(&app, &fake, &device).await;
    assert_eq!(state_of(&app, &device).await["tries"], 0);
}

/// A question is not sent a second time by itself because nobody answered.
#[tokio::test]
async fn nothing_that_was_signed_is_sent_twice() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.does(Does::HangsUp);
    let before = fake.signed();
    poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(fake.signed(), before + 1);
}

/// Who asked went away: the answer still arrives, and is a refusal.
#[tokio::test]
async fn a_refusal_nobody_waits_for_is_heard_all_the_same() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.does(Does::RefusesInside);
    fake.takes(Duration::from_millis(300));
    let gave_up = timeout(
        Duration::from_millis(250),
        poll(&app, &fake, &device, &login),
    )
    .await;
    assert!(gave_up.is_err());
    let started = tokio::time::Instant::now();
    while state_of(&app, &device).await["stopped"] != true {
        assert!(started.elapsed() < Duration::from_secs(20));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_refusal_is_remembered_across_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let fake = Fake::start(Ways {
        lock_after: Some(5),
        ..Ways::default()
    })
    .await;
    let (device, login) = {
        let app = app_at(folder.path());
        let login = credential(&app, "cameras", PASSWORD).await;
        let device = device(&app, "gate", "uniview_camera", Some(&login)).await;
        worked_once(&app, &fake, &device).await;
        fake.camera().misbehave(&[Fault::Refuses]);
        a_minute_later(&app, &device);
        poll(&app, &fake, &device, &login).await.err().unwrap();
        by_hand(&app, &fake, &device, wrong(0)).await.unwrap();
        (device, login)
    };
    let app = app_at(folder.path());
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_stopped");
    let err = by_hand(&app, &fake, &device, wrong(1)).await.unwrap_err();
    assert_eq!(reason(&err), "login_count");
    assert_eq!(fake.wrong_tries(), 2);
}

/// The program was killed while the question was on its way.
#[tokio::test]
async fn a_try_that_was_on_its_way_when_the_program_ended_counts() {
    let (folder, afterwards) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let app = app_at(folder.path());
    let login = credential(&app, "cameras", PASSWORD).await;
    let device = device(&app, "gate", "uniview_camera", Some(&login)).await;
    let visitor = visitor(&app, &device, By::Hand);
    let offered = from_vault(&app, &login, List::Device).unwrap();
    let mut place = place(&app, &visitor, &offered, None).await.unwrap();
    place.leaves();
    // What is in the files at this moment is what a killed program leaves.
    for file in std::fs::read_dir(folder.path()).unwrap() {
        let file = file.unwrap();
        if file.file_type().unwrap().is_file() {
            std::fs::copy(file.path(), afterwards.path().join(file.file_name())).unwrap();
        }
    }
    let after = app_at(afterwards.path());
    assert_eq!(state_of(&after, &device).await["tries"], 1);
    assert!(place.has_two());
}

fn visitor(app: &App, device: &Device, by: By) -> Visitor {
    Visitor {
        device: device.clone(),
        make: make_of(app, device),
        way: Way::Web,
        by,
        lane: Lane::Question,
        this_one: false,
    }
}

/// A question that gave up before it was sent was no try.
#[tokio::test]
async fn a_place_that_was_not_used_is_given_back() {
    let (app, _fake, device, login) = guarded(5, "uniview_camera").await;
    let visitor = visitor(&app, &device, By::Hand);
    let offered = from_vault(&app, &login, List::Device).unwrap();
    for _ in 0..5 {
        let place = place(&app, &visitor, &offered, None).await.unwrap();
        assert_eq!(state_of(&app, &device).await["tries"], 1);
        drop(place);
    }
    assert_eq!(state_of(&app, &device).await["tries"], 0);
}

/// A new password in the vault is a login nobody has tried. The old one stays
/// refused, and what was tried counts on.
#[tokio::test]
async fn a_changed_password_is_a_new_login() {
    let (app, fake, _, login) = guarded(5, "uniview_camera").await;
    let bad = credential(&app, "typed wrong", "S3cret").await;
    let yard = device(&app, "yard", "uniview_camera", Some(&bad)).await;
    let tried = by_hand(&app, &fake, &yard, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "refused");
    let rename = json!({"id": bad, "name": "cameras in the yard"});
    app.rpc("credentials.update", rename).await.unwrap();
    assert_eq!(state_of(&app, &yard).await["word"], "refused_or_locked");

    app.rpc(
        "credentials.update",
        json!({"id": bad, "password": PASSWORD}),
    )
    .await
    .unwrap();
    let now = state_of(&app, &yard).await;
    assert_eq!(
        (&now["word"], &now["stopped"], &now["tries"]),
        (&json!("not_tried"), &json!(false), &json!(1))
    );
    worked_once(&app, &fake, &yard).await;
    drop(login);
}

/// Somebody added the camera twice: by its address and by its name. It is the
/// same lock.
#[tokio::test]
async fn a_second_entry_for_the_same_device_does_not_begin_anew() {
    let (app, fake, gate, login) = guarded(5, "uniview_camera").await;
    let twin = app
        .rpc(
            "devices.create",
            json!({"name": "gate again", "address": "localhost", "profile": "uniview_camera", "credential_id": login, "transport": "none"}),
        )
        .await
        .unwrap();
    let twin = crate::inventory::get(&app, twin["id"].as_str().unwrap()).unwrap();
    by_hand(&app, &fake, &gate, wrong(0)).await.unwrap();
    by_hand(&app, &fake, &twin, wrong(1)).await.unwrap();
    for device in [&gate, &twin] {
        let err = by_hand(&app, &fake, device, wrong(2)).await.unwrap_err();
        assert_eq!(reason(&err), "login_count");
    }
    assert_eq!(fake.wrong_tries(), 2);
}

/// The same by its name and by its address, for a make that calls every one of
/// its devices alike: then only where the name leads says it.
#[tokio::test]
async fn a_name_that_leads_to_the_address_of_another_entry_is_that_device() {
    let (app, fake, gate) = all_called_alike().await;
    let named = at(&app, "gate again", json!({"address": "localhost"})).await;
    by_hand(&app, &fake, &named, wrong(0)).await.unwrap();
    by_hand(&app, &fake, &gate, wrong(1)).await.unwrap();
    for device in [&gate, &named] {
        let err = by_hand(&app, &fake, device, wrong(2)).await.unwrap_err();
        assert_eq!(reason(&err), "login_count");
    }
    assert_eq!(fake.wrong_tries(), 2);
}

/// Once directly and once through a jump host. That may be another network
/// with the same numbers in it; until something says so the tries are shared.
#[tokio::test]
async fn an_address_behind_a_jump_host_may_be_the_one_in_front_of_it() {
    let (app, _fake, gate) = all_called_alike().await;
    let mut behind = Vec::new();
    for site in ["east", "west"] {
        let jump = at(
            &app,
            site,
            json!({"address": "192.0.2.1", "transport": "ssh"}),
        )
        .await;
        behind.push(
            at(
                &app,
                &format!("{site} gate"),
                json!({"jump_device_id": jump.id}),
            )
            .await,
        );
    }
    let tries = async |device: &Device| state_of(&app, device).await["tries"].clone();
    let sent = async |device: &Device| {
        let login = typed(&app, NAME, "not this", List::Device);
        let visitor = visitor(&app, device, By::Hand);
        let mut place = place(&app, &visitor, &login, Some("DVR")).await.unwrap();
        place.leaves();
        place.refused(Word::Refused);
    };
    sent(&behind[0]).await;
    assert_eq!(tries(&gate).await, 1);
    assert_eq!(tries(&behind[1]).await, 0, "two sites are two networks");
    sent(&gate).await;
    assert_eq!(tries(&behind[0]).await, 2);
    assert_eq!(tries(&behind[1]).await, 1);
}

/// A router forwards a port to each of two cameras of one make: one address,
/// one name for both, and two certificates.
#[tokio::test]
async fn two_cameras_behind_one_address_are_told_apart_by_port_and_certificate() {
    let (app, one, gate) = all_called_alike().await;
    let other = Fake::start(Ways {
        realm: "DVR",
        ..Ways::default()
    })
    .await;
    other.changes_its_certificate();
    let yard = at(&app, "yard", json!({})).await;
    for number in 0..2 {
        by_hand(&app, &one, &gate, wrong(number)).await.unwrap();
    }
    assert_eq!(state_of(&app, &yard).await["tries"], 2, "nobody saw it yet");
    worked_once(&app, &other, &yard).await;
    assert_eq!(state_of(&app, &yard).await["tries"], 0);
    assert_eq!(state_of(&app, &gate).await["tries"], 2);
}

/// Whoever reads that a recorder refused a login wants to know where else it
/// ends and where it goes on.
#[tokio::test]
async fn the_record_of_a_refusal_says_where_the_login_goes_on() {
    let (app, recorder, gate, login) = guarded(5, "uniview_camera").await;
    let twin = at(&app, "gate again", json!({"credential_id": login})).await;
    let camera = Fake::start(Ways {
        realm: "Login to 1A2B3C4D5E6F7081",
        ..Ways::default()
    })
    .await;
    let yard = at(&app, "yard", json!({"credential_id": login})).await;
    for (fake, device) in [(&recorder, &gate), (&recorder, &twin), (&camera, &yard)] {
        worked_once(&app, fake, device).await;
    }
    recorder.camera().misbehave(&[Fault::Refuses]);
    a_minute_later(&app, &gate);
    poll(&app, &recorder, &gate, &login).await.err().unwrap();
    let audit = app
        .rpc("audit.list", json!({"text": "login.refused"}))
        .await
        .unwrap();
    let entry = audit["entries"][0].to_string();
    assert!(
        entry.contains("goes on being used at 1 other device"),
        "{entry}"
    );
    assert!(
        entry.contains(&twin.id) && !entry.contains(&yard.id),
        "{entry}"
    );
    // And so it does.
    poll(&app, &camera, &yard, &login).await.unwrap();
    let err = poll(&app, &recorder, &twin, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_stopped");
}

/// The password was changed at one camera after the other, and then once in the
/// vault: nobody has to press anything at forty cameras.
#[tokio::test]
async fn a_new_password_in_the_vault_is_used_everywhere_without_a_press() {
    const OLD: &str = "the one of last year";
    let (app, _, _, _) = guarded(5, "uniview_camera").await;
    let login = credential(&app, "all cameras", PASSWORD).await;
    let mut all = Vec::new();
    for (name, realm) in [
        ("one", "Login to 1A2B3C4D5E6F7081"),
        ("two", "Login to 1A2B3C4D5E6F7082"),
        ("three", "Login to 1A2B3C4D5E6F7083"),
    ] {
        let fake = Fake::start(Ways {
            realm,
            lock_after: Some(3),
            ..Ways::default()
        })
        .await;
        let device = at(&app, name, json!({"credential_id": login})).await;
        worked_once(&app, &fake, &device).await;
        all.push((fake, device));
    }
    let set = async |password: &str| {
        let params = json!({"id": login, "password": password});
        app.rpc("credentials.update", params).await.unwrap();
    };
    // The vault knows another one than the cameras, as it does in between.
    set(OLD).await;
    for (fake, device) in &all {
        let err = poll(&app, fake, device, &login).await.err().unwrap();
        assert_eq!(reason(&err), "login_refused");
        let err = poll(&app, fake, device, &login).await.err().unwrap();
        assert_eq!(reason(&err), "login_stopped");
    }
    set(PASSWORD).await;
    for (fake, device) in &all {
        poll(&app, fake, device, &login).await.unwrap();
    }
    // The other way round the vault was first, and one press is for all. The
    // wrong one from before counts for half an hour, so there has to be room.
    for (fake, device) in &all {
        lock_was_read(&app, &device.id, lock(5, None)).unwrap();
        fake.camera().misbehave(&[Fault::Refuses]);
        a_minute_later(&app, device);
        poll(&app, fake, device, &login).await.err().unwrap();
        fake.camera().misbehave(&[]);
    }
    let ids: Vec<&String> = all.iter().map(|(_, device)| &device.id).collect();
    let rows = app
        .rpc("logins.forget", json!({"device_ids": ids}))
        .await
        .unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 3);
    for (fake, device) in &all {
        poll(&app, fake, device, &login).await.unwrap();
    }
    let unlocked = json!({"device_ids": ids, "unlocked": true});
    let err = app.rpc("logins.forget", unlocked).await.unwrap_err();
    assert_eq!(err.code, "invalid");
}

/// A picture runs, a reading asks and somebody tries the login, all in the
/// moment after the password was changed at the camera. Three are its lock.
#[tokio::test]
async fn whatever_is_asked_at_once_when_the_password_changes_locks_nothing() {
    let (app, fake, device, login) = guarded(3, "uniview_camera").await;
    for _ in 0..3 {
        fake.camera().misbehave(&[]);
        worked_once(&app, &fake, &device).await;
        fake.takes(Duration::from_millis(30));
        fake.camera().misbehave(&[Fault::Refuses]);
        let asked = || poll(&app, &fake, &device, &login);
        let _ = tokio::join!(
            asked(),
            watch(&app, &fake, &device, &login, By::Itself),
            by_hand(&app, &fake, &device, json!({})),
            asked(),
            watch(&app, &fake, &device, &login, By::Using),
            by_hand(&app, &fake, &device, json!({"way": "rtsp"})),
        );
        assert!(fake.wrong_tries() < 3, "{} wrong tries", fake.wrong_tries());
        let unlocked = Lock {
            forgets_s: Some(0),
            ..lock(3, None)
        };
        lock_was_read(&app, &device.id, unlocked).unwrap();
        let params = json!({"device_id": device.id, "unlocked": true});
        app.rpc("logins.forget", params).await.unwrap();
    }
}

#[tokio::test]
async fn a_refusal_at_one_entry_stops_the_other_one_of_the_same_device() {
    let (app, fake, gate, login) = guarded(5, "uniview_camera").await;
    let twin = app
        .rpc(
            "devices.create",
            json!({"name": "gate again", "address": "localhost", "profile": "uniview_camera", "credential_id": login, "transport": "none"}),
        )
        .await
        .unwrap();
    let twin = crate::inventory::get(&app, twin["id"].as_str().unwrap()).unwrap();
    worked_once(&app, &fake, &gate).await;
    worked_once(&app, &fake, &twin).await;
    fake.camera().misbehave(&[Fault::Refuses]);
    a_minute_later(&app, &gate);
    poll(&app, &fake, &gate, &login).await.err().unwrap();
    let err = poll(&app, &fake, &twin, &login).await.err().unwrap();
    assert_eq!(reason(&err), "login_stopped");
    assert_eq!(fake.wrong_tries(), 1);
}

/// To remove the camera and add it again is what people do when it does not
/// work.
#[tokio::test]
async fn a_device_that_was_removed_and_added_again_is_not_forgotten() {
    let (app, fake, gate, login) = guarded(3, "uniview_camera").await;
    for number in 0..2 {
        by_hand(&app, &fake, &gate, wrong(number)).await.unwrap();
    }
    app.rpc("devices.delete", json!({"ids": [gate.id]}))
        .await
        .unwrap();
    let again = device(&app, "gate", "uniview_camera", Some(&login)).await;
    let err = by_hand(&app, &fake, &again, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "login_count");
    assert_eq!(fake.wrong_tries(), 2);
}

#[tokio::test]
async fn nobody_is_signed_in_to_for_the_first_time_by_itself() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    let err = poll(&app, &fake, &device, &login).await.err().unwrap();
    assert_eq!(reason(&err), "first_sign_in");
    let err = watch(&app, &fake, &device, &login, By::Itself)
        .await
        .err()
        .unwrap();
    assert_eq!(reason(&err), "first_sign_in");
    assert_eq!((fake.connections(), fake.heard().len()), (0, 0));
}

async fn a_switch_shows(app: &App, switch: &Device, ip: &str, mac: &str) {
    collect::store_many(
        app,
        &switch.id,
        vec![(
            Kind::Arp,
            vec![json!({"ip": ip, "mac": mac, "interface": "vlan9", "age": "1"})],
        )],
        "test",
    )
    .unwrap();
}

#[tokio::test]
async fn a_new_address_is_signed_in_to_only_after_a_switch_showed_its_mac() {
    const MAC: &str = "bc32.5f00.1122";
    let (app, fake, mut gate, login) = guarded(5, "uniview_camera").await;
    let switch = app
        .rpc(
            "devices.create",
            json!({"name": "sw", "address": "192.0.2.1", "profile": "cisco_ios"}),
        )
        .await
        .unwrap();
    let switch = crate::inventory::get(&app, switch["id"].as_str().unwrap()).unwrap();
    a_switch_shows(&app, &switch, "127.0.0.1", MAC).await;
    worked_once(&app, &fake, &gate).await;
    poll(&app, &fake, &gate, &login).await.unwrap();

    // Another address was typed, or read somewhere. Who is there?
    let moved = json!({"id": gate.id, "address": "127.0.0.2"});
    app.rpc("devices.update", moved).await.unwrap();
    gate = crate::inventory::get(&app, &gate.id).unwrap();
    let asked = fake.heard().len();
    let err = poll(&app, &fake, &gate, &login).await.err().unwrap();
    assert_eq!(reason(&err), "other_device", "{err:?}");
    // A person is asked as well, and has to say it.
    let err = by_hand(&app, &fake, &gate, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "other_device");

    a_switch_shows(&app, &switch, "127.0.0.2", "aa:bb:cc:00:00:01").await;
    let err = poll(&app, &fake, &gate, &login).await.err().unwrap();
    assert_eq!(reason(&err), "other_device");
    assert_eq!(fake.heard().len(), asked, "nothing was even asked there");

    a_switch_shows(&app, &switch, "127.0.0.2", "BC:32:5F:00:11:22").await;
    poll(&app, &fake, &gate, &login)
        .await
        .expect("a switch shows it there");
}

/// The lease ended, and the address is somebody else's now.
#[tokio::test]
async fn an_address_that_belongs_to_another_mac_is_left_alone() {
    let (app, fake, gate, login) = guarded(5, "uniview_camera").await;
    let switch = device(&app, "sw", "cisco_ios", None).await;
    a_switch_shows(&app, &switch, "127.0.0.1", "00:00:5e:00:53:01").await;
    worked_once(&app, &fake, &gate).await;
    tokio::time::sleep(Duration::from_millis(5)).await;
    a_switch_shows(&app, &switch, "127.0.0.1", "00:00:5e:00:53:02").await;
    let asked = fake.heard().len();
    for err in [
        poll(&app, &fake, &gate, &login).await.err().unwrap(),
        watch(&app, &fake, &gate, &login, By::Using)
            .await
            .err()
            .unwrap(),
        by_hand(&app, &fake, &gate, json!({})).await.unwrap_err(),
    ] {
        assert_eq!(reason(&err), "other_device");
    }
    assert_eq!(fake.heard().len(), asked);
    // It was exchanged, and a person says so.
    let tried = by_hand(&app, &fake, &gate, json!({"this_one": true}))
        .await
        .unwrap();
    assert_eq!(tried["ended"], "worked");
    poll(&app, &fake, &gate, &login).await.unwrap();
}

/// No switch is read, and the device at the address asks for the login under
/// another name than the one that took it.
#[tokio::test]
async fn a_device_that_calls_itself_by_another_name_gets_no_login() {
    let (app, fake, gate, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &gate).await;
    let other = Fake::start(Ways {
        realm: "Login to 9999AAAA0000BBBB",
        tls: false,
        ..Ways::default()
    })
    .await;
    // The certificate would have told as well: this one is asked in clear.
    let plain = json!({"http": true});
    let err = by_hand(&app, &other, &gate, plain).await.unwrap_err();
    assert_eq!(reason(&err), "other_device", "{err:?}");
    assert_eq!((other.heard().len(), other.signed()), (1, 0));
    poll(&app, &fake, &gate, &login).await.unwrap();
}

fn says(left: u32, locked: &str) -> String {
    format!(
        "<userCheck><statusValue>401</statusValue><lockStatus>{locked}</lockStatus><unlockTime>600</unlockTime><retryLoginTime>{left}</retryLoginTime></userCheck>"
    )
}

/// Of two things that say different things about the tries that are left the
/// device is right: others try as well.
#[tokio::test]
async fn a_device_that_says_how_many_tries_are_left_is_believed() {
    let (app, fake, gate, _) = guarded(9, "hikvision_camera").await;
    fake.says("<DeviceInfo><deviceName>gate</deviceName><model>X1</model></DeviceInfo>");
    fake.tells_everybody("/ISAPI/Security/userCheck", &says(1, "unlock"));
    let err = by_hand(&app, &fake, &gate, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "login_count", "{err:?}");
    assert_eq!((fake.signed(), fake.wrong_tries()), (0, 0));
    let now = state_of(&app, &gate).await;
    assert_eq!((&now["tries"], &now["tries_left"]), (&json!(0), &json!(1)));

    fake.tells_everybody("/ISAPI/Security/userCheck", &says(0, "locked"));
    let err = by_hand(&app, &fake, &gate, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "login_locked");
    let until = state_of(&app, &gate).await["locked_until"]
        .as_i64()
        .unwrap()
        - now_ms();
    assert!((590_000..=600_000).contains(&until), "{until}");
}

/// More of them than the three that would be assumed.
#[tokio::test]
async fn a_device_that_gives_seven_tries_gives_seven() {
    let (app, fake, gate, _) = guarded(9, "hikvision_camera").await;
    fake.tells_everybody("/ISAPI/Security/userCheck", &says(7, "unlock"));
    for number in 0..4 {
        let tried = by_hand(&app, &fake, &gate, wrong(number)).await.unwrap();
        assert_eq!(tried["ended"], "refused");
    }
}

#[tokio::test]
async fn the_standard_signs_in_through_the_same_door() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    fake.says(&information());
    let onvif = json!({"way": "onvif"});
    let tried = by_hand(&app, &fake, &device, onvif.clone()).await.unwrap();
    assert_eq!(tried["ended"], "worked", "{tried}");
    standard(&app, &fake, &device, &login, By::Itself)
        .await
        .unwrap();
    // A good login that is refused is asked about once more before the
    // engine believes it; the count has both.
    fake.camera().misbehave(&[Fault::Refuses]);
    let err = standard(&app, &fake, &device, &login, By::Itself).await;
    assert!(err.is_ok(), "{err:?}");
    let now = state_of(&app, &device).await;
    assert_eq!(now["stopped"], true, "{now}");
    let tries = now["tries"].as_u64().unwrap();
    assert_eq!(u64::from(fake.wrong_tries()), tries);
    assert!((1..=2).contains(&tries));
    // Nobody sat there: the record is all there is of it.
    let audit = app
        .rpc("audit.list", json!({"text": "login.refused"}))
        .await
        .unwrap();
    assert_eq!(audit["entries"].as_array().unwrap().len(), 1, "{audit}");
}

async fn standard(app: &App, fake: &Fake, device: &Device, login: &str, by: By) -> AppResult<bool> {
    let make = make_of(app, device);
    let offered = from_vault(app, login, Way::Onvif.list(make.as_deref()))?;
    let visitor = Visitor {
        way: Way::Onvif,
        ..visitor(app, device, by)
    };
    let reach = Reach {
        tls: fake.speaks_tls(),
        port: fake.port(),
    };
    crate::stream::standard::try_login(app, &visitor, offered, reach).await
}

/// A server without a battery in its clock learns the time a minute after it
/// started. Its tries are a minute old then, and not ten years.
#[tokio::test]
async fn a_clock_that_is_set_forgets_no_try_and_keeps_none_too_long() {
    const YEARS: i64 = 10 * 365 * 24 * 60 * 60_000;
    let (app, fake, device, _) = guarded(3, "uniview_camera").await;
    for number in 0..2 {
        by_hand(&app, &fake, &device, wrong(number)).await.unwrap();
    }
    let ledger = app.state::<Ledger>();
    let tries = |now: i64| ledger.view(&device, Manual::default(), now, |view| view.ours());
    let (steady, wall) = (Instant::now(), now_ms());
    let minute = Duration::from_secs(60);
    // Time goes by, and nothing else happens.
    assert_eq!(tries(ledger.look_at(steady + minute, wall + 60_000)), 2);
    for by in [YEARS, -YEARS] {
        let set = ledger.look_at(steady + minute, wall + by);
        assert_eq!(tries(set), 2, "set by {by}");
        assert_eq!(tries(set + 20 * 60_000), 2);
        assert_eq!(tries(set + 31 * 60_000), 0, "set by {by}");
    }
}

/// The words of the ledger have no password in them, nor the name of an
/// account.
#[tokio::test]
async fn the_ledger_holds_no_secret() {
    let folder = tempfile::tempdir().unwrap();
    let app = app_at(folder.path());
    let fake = Fake::start(Ways::default()).await;
    let login = credential(&app, "cameras", PASSWORD).await;
    let device = device(&app, "gate", "uniview_camera", Some(&login)).await;
    worked_once(&app, &fake, &device).await;
    by_hand(
        &app,
        &fake,
        &device,
        json!({"username": "somebody-else", "password": "Typed-by-hand-1"}),
    )
    .await
    .unwrap();
    let books: Vec<Value> = app.store().list(LOGINS).unwrap();
    let audit = app.rpc("audit.list", json!({})).await.unwrap();
    let text = format!("{books:?} {audit}");
    assert!(text.contains(&login));
    for secret in [PASSWORD, "Typed-by-hand-1", "somebody-else"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    // Nor do the files they are in. Two of them Windows lets nobody read while
    // the program runs, and they hold no words: the one that keeps a second
    // program out, and the index of the database's log of writes.
    let mut read = 0;
    for file in std::fs::read_dir(folder.path()).unwrap() {
        let file = file.unwrap();
        let name = file.file_name().to_string_lossy().into_owned();
        let locked = name == "nocturne.lock" || name.ends_with("-shm");
        if locked || !file.file_type().unwrap().is_file() {
            continue;
        }
        let bytes = std::fs::read(file.path()).unwrap_or_else(|err| panic!("{name}: {err}"));
        let holds = |text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
        for secret in [PASSWORD, "Typed-by-hand-1", "somebody-else"] {
            assert!(!holds(secret), "{secret} in {name}");
        }
        read += usize::from(holds(&login));
    }
    assert!(read > 0, "the ledger is in none of the files");
}

/// The password was changed at the device, and a person lifted the stop without
/// knowing. From then on it is a login like any other: what this device says
/// to it counts, whatever it says.
#[tokio::test]
async fn a_login_that_was_refused_is_not_trusted_because_the_stop_was_lifted() {
    let (app, fake, device, login) = guarded(5, "uniview_camera").await;
    worked_once(&app, &fake, &device).await;
    fake.camera().misbehave(&[Fault::Refuses]);
    a_minute_later(&app, &device);
    poll(&app, &fake, &device, &login).await.err().unwrap();
    app.rpc("logins.forget", json!({"device_id": device.id}))
        .await
        .unwrap();
    fake.camera().misbehave(&[]);
    fake.does(Does::Forbids);
    poll(&app, &fake, &device, &login).await.unwrap();
    let now = state_of(&app, &device).await;
    assert_eq!((&now["stopped"], &now["tries"]), (&json!(true), &json!(2)));
}

/// It was unlocked at the device before the time was over, and says so; and no
/// word of a device shuts anybody out for a hundred years.
#[tokio::test]
async fn a_lock_ends_when_the_device_says_so_and_lasts_a_day_at_most() {
    let (app, fake, gate, _) = guarded(9, "hikvision_camera").await;
    let answer = "<DeviceInfo><deviceName>gate</deviceName><model>X1</model></DeviceInfo>";
    fake.says(answer);
    let ages = says(0, "locked").replace("600", "4294967295");
    fake.tells_everybody("/ISAPI/Security/userCheck", &ages);
    let err = by_hand(&app, &fake, &gate, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "login_locked");
    let until = state_of(&app, &gate).await["locked_until"].as_i64();
    assert!(until.unwrap() <= now_ms() + 24 * 60 * 60_000);

    // Without a time it is the one of the manual.
    let no_time = says(0, "locked").replace("600", "");
    fake.tells_everybody("/ISAPI/Security/userCheck", &no_time);
    by_hand(&app, &fake, &gate, json!({})).await.unwrap_err();
    let until = state_of(&app, &gate).await["locked_until"].as_i64();
    let minutes = (until.unwrap() - now_ms() + 30_000) / 60_000;
    assert_eq!(minutes, 30);

    fake.tells_everybody("/ISAPI/Security/userCheck", &says(5, "unlock"));
    worked_once(&app, &fake, &gate).await;
}

/// Waiting does not help where nothing is ever forgotten, also while one try
/// is left that is kept for the login that works, and also for tries of an
/// entry that is not in the list any more.
#[tokio::test]
async fn whoever_unlocked_a_device_that_never_forgets_can_say_so() {
    let (app, fake, gate, login) = guarded(9, "uniview_camera").await;
    lock_was_read(&app, &gate.id, lock(3, Some(0))).unwrap();
    worked_once(&app, &fake, &gate).await;
    by_hand(&app, &fake, &gate, wrong(0)).await.unwrap();
    let err = by_hand(&app, &fake, &gate, wrong(1)).await.unwrap_err();
    assert!(err.message.contains("never forgets"), "{}", err.message);
    let unlocked = |device: &Device| json!({"device_id": device.id, "unlocked": true});
    app.rpc("logins.forget", unlocked(&gate)).await.unwrap();
    by_hand(&app, &fake, &gate, wrong(2)).await.unwrap();

    app.rpc("devices.delete", json!({"ids": [gate.id]}))
        .await
        .unwrap();
    let again = device(&app, "gate", "uniview_camera", Some(&login)).await;
    lock_was_read(&app, &again.id, lock(3, Some(0))).unwrap();
    assert_eq!(state_of(&app, &again).await["tries"], 1);
    app.rpc("logins.forget", unlocked(&again)).await.unwrap();
    assert_eq!(state_of(&app, &again).await["tries"], 0);
}

/// The other try hangs. That is no reason to ask in clear, which is what a
/// person is offered where nobody answers over HTTPS.
#[tokio::test(start_paused = true)]
async fn a_try_that_waits_for_another_one_says_that() {
    let (app, _fake, device, login) = guarded(5, "uniview_camera").await;
    let visitor = visitor(&app, &device, By::Hand);
    let offered = from_vault(&app, &login, List::Device).unwrap();
    let first = place(&app, &visitor, &offered, None).await.unwrap();
    let err = place(&app, &visitor, &offered, None).await.err().unwrap();
    assert_eq!((err.code, reason(&err)), ("timeout", "login_busy"));
    drop(first);
    place(&app, &visitor, &offered, None).await.unwrap();
}

/// A device that was allowed to be told the password could call itself by it,
/// and what it calls itself is kept.
#[tokio::test]
async fn a_name_with_our_password_in_it_is_not_kept() {
    let (app, _fake, device, login) = guarded(5, "uniview_camera").await;
    let visitor = visitor(&app, &device, By::Hand);
    let offered = from_vault(&app, &login, List::Device).unwrap();
    let reach = Reach {
        tls: true,
        port: 443,
    };
    for (name, kept) in [
        (format!("Login to {PASSWORD}"), false),
        (REALM.into(), true),
    ] {
        let mut place = place(&app, &visitor, &offered, Some(&name)).await.unwrap();
        place.leaves();
        place.worked(Some(&name), reach);
        let books: Vec<Value> = app.store().list(LOGINS).unwrap();
        assert_eq!(books[0].to_string().contains(&name), kept, "{books:?}");
    }
}

/// A newer build wrote it, or the disk did. The program starts, and the
/// device waits for a person.
#[tokio::test]
async fn a_book_that_cannot_be_read_keeps_nobody_from_working() {
    let folder = tempfile::tempdir().unwrap();
    let fake = Fake::start(Ways::default()).await;
    let (gate, yard, login) = {
        let app = app_at(folder.path());
        let login = credential(&app, "cameras", PASSWORD).await;
        let gate = device(&app, "gate", "uniview_camera", Some(&login)).await;
        let yard = device(&app, "yard", "uniview_camera", Some(&login)).await;
        for device in [&gate, &yard] {
            worked_once(&app, &fake, device).await;
        }
        let mut book: Value = app.store().require(LOGINS, &gate.id, "book").unwrap();
        book["logins"][0]["word"] = json!("a word of next year");
        app.store().put(LOGINS, &gate.id, &book).unwrap();
        (gate, yard, login)
    };
    let app = app_at(folder.path());
    let err = poll(&app, &fake, &gate, &login).await.err().unwrap();
    assert_eq!(reason(&err), "first_sign_in");
    poll(&app, &fake, &yard, &login).await.unwrap();
    worked_once(&app, &fake, &gate).await;
}

/// Of several tables the newest is believed, and a switch that is gone says
/// nothing any more.
#[tokio::test]
async fn the_newest_table_says_who_has_an_address() {
    let (app, _fake, gate, _) = guarded(5, "uniview_camera").await;
    let one = device(&app, "one", "cisco_ios", None).await;
    let two = device(&app, "two", "cisco_ios", None).await;
    let shown = || {
        let ledger = app.state::<Ledger>();
        let shown = ledger.tables.shown(&app, &gate, now_ms());
        shown.map(|(mac, _)| mac)
    };
    assert_eq!(shown(), None);
    for (switch, mac) in [(&one, "00005e005301"), (&two, "00005e005302")] {
        a_switch_shows(&app, switch, "127.0.0.1", mac).await;
        assert_eq!(shown().as_deref(), Some(mac));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    app.rpc("devices.delete", json!({"ids": [two.id]}))
        .await
        .unwrap();
    assert_eq!(shown().as_deref(), Some("00005e005301"));
    a_switch_shows(&app, &one, "192.0.2.9", "00005e005301").await;
    assert_eq!(shown(), None);
}

/// What the device did not say it remembers for is waited for long enough, and
/// not for ever.
mod arithmetic {
    use super::super::book::*;
    use pretty_assertions::assert_eq;

    const MINUTE: i64 = 60_000;

    fn key(version: u64) -> Key {
        Key {
            credential_id: Some("vault".into()),
            version,
            list: List::Device,
        }
    }

    fn tried(id: u64, at: i64, version: u64, went: Went) -> Try {
        Try {
            id,
            at,
            key: key(version),
            host: "h".into(),
            went,
        }
    }

    fn view(book: &Book, now: i64) -> View<'_> {
        View {
            own: book,
            others: vec![],
            copies: vec![],
            manual: Manual {
                tries: Some(5),
                minutes: Some(5),
            },
            now,
        }
    }

    fn by_itself(book: &Book, version: u64, now: i64) -> Answer {
        view(book, now).ask(&key(version), By::Itself, Turn::Question)
    }

    #[test]
    fn the_number_in_a_manual_is_never_relied_on() {
        let mut book = Book::default();
        for id in 0..2 {
            book.tries.push(tried(id, 0, id, Went::Refused));
        }
        let answer = view(&book, 1).ask(&key(9), By::Hand, Turn::Question);
        assert!(
            matches!(
                answer,
                Answer::No(Why::Count {
                    limit: 3,
                    read: false,
                    ..
                })
            ),
            "{answer:?}"
        );
    }

    #[test]
    fn a_wrong_try_counts_for_half_an_hour_where_the_device_says_nothing() {
        let mut book = Book::default();
        for id in 0..2 {
            book.tries
                .push(tried(id, id as i64 * MINUTE, id, Went::Refused));
        }
        let asks = |now| view(&book, now).ask(&key(9), By::Hand, Turn::Question);
        assert!(matches!(asks(30 * MINUTE - 1), Answer::No(_)));
        assert_eq!(asks(30 * MINUTE + 1), Answer::Go);
    }

    #[test]
    fn a_device_that_never_forgets_is_never_forgotten() {
        let mut book = Book {
            lock: Some(Lock {
                enabled: true,
                tries: Some(3),
                minutes: None,
                forgets_s: Some(0),
                read_at: 0,
            }),
            ..Book::default()
        };
        for id in 0..2 {
            book.tries.push(tried(id, 0, id, Went::Refused));
        }
        let year = 365 * 24 * 60 * MINUTE;
        prune(&mut book, year);
        let answer = view(&book, year).ask(&key(9), By::Hand, Turn::Question);
        assert!(
            matches!(answer, Answer::No(Why::Count { until: None, .. })),
            "{answer:?}"
        );
        assert!(view(&book, year).never_ends());
    }

    #[test]
    fn a_device_that_locks_nobody_out_can_be_tried_without_end() {
        let mut book = Book {
            lock: Some(Lock {
                enabled: false,
                tries: None,
                minutes: None,
                forgets_s: None,
                read_at: 0,
            }),
            ..Book::default()
        };
        for id in 0..40 {
            book.tries.push(tried(id, 0, id, Went::Refused));
        }
        assert_eq!(
            view(&book, 1).ask(&key(99), By::Hand, Turn::Question),
            Answer::Go
        );
        assert_eq!(view(&book, 1).limit(), None);
    }

    /// Only on a make that does not say which of the two it is, and once: the
    /// second refusal was no lock.
    #[test]
    fn a_login_that_worked_is_tried_once_more_when_the_lock_time_is_over() {
        let mut book = Book::default();
        book.worked(&key(1), 0);
        book.refused(&key(1), Word::RefusedOrLocked, 10 * MINUTE);
        assert!(matches!(
            by_itself(&book, 1, 14 * MINUTE),
            Answer::No(Why::Stopped { .. })
        ));
        assert_eq!(by_itself(&book, 1, 15 * MINUTE), Answer::Go);
        book.refused(&key(1), Word::RefusedOrLocked, 15 * MINUTE);
        assert!(matches!(
            by_itself(&book, 1, 900 * MINUTE),
            Answer::No(Why::Stopped { .. })
        ));

        let mut never = Book::default();
        never.refused(&key(1), Word::RefusedOrLocked, 0);
        assert!(matches!(
            by_itself(&never, 1, 900 * MINUTE),
            Answer::No(Why::Stopped { .. })
        ));
    }

    #[test]
    fn a_device_that_says_it_is_locked_is_left_alone_until_then() {
        let mut book = Book::default();
        book.worked(&key(1), 0);
        book.locked_until = Some(10 * MINUTE);
        for by in [By::Itself, By::Using, By::Hand] {
            assert_eq!(
                view(&book, MINUTE).ask(&key(1), by, Turn::Now),
                Answer::No(Why::Locked { until: 10 * MINUTE })
            );
        }
        assert_eq!(by_itself(&book, 1, 10 * MINUTE), Answer::Go);
    }

    #[test]
    fn until_a_login_is_known_to_work_one_is_sent_at_a_time() {
        let mut book = Book::default();
        book.tries
            .push(tried(1, 0, 1, Went::Open { stream: false }));
        let asks = |turn| view(&book, 1).ask(&key(1), By::Hand, turn);
        assert_eq!(asks(Turn::Question), Answer::Wait);
        assert_eq!(asks(Turn::Stream), Answer::Wait);
        // Also the stop: two that go at once could be two wrong tries.
        assert_eq!(asks(Turn::Now), Answer::Wait);
    }

    /// Its password was changed at the device, and another login works there
    /// now: the one that is left belongs to that one.
    #[test]
    fn a_login_that_worked_once_cannot_use_up_the_try_of_one_that_works() {
        let mut book = Book::default();
        for version in [1, 2] {
            let mut key = key(version);
            key.credential_id = Some(format!("vault {version}"));
            book.worked(&key, 0);
        }
        let (old, good) = (book.logins[0].key.clone(), book.logins[1].key.clone());
        let mut refused = tried(1, MINUTE, 1, Went::Refused);
        refused.key = old.clone();
        book.tries.push(refused);
        book.refused(&old, Word::RefusedOrLocked, MINUTE);
        let asks = |key: &Key| view(&book, 2 * MINUTE).ask(key, By::Hand, Turn::Question);
        assert!(
            matches!(asks(&old), Answer::No(Why::Count { kept: true, .. })),
            "{:?}",
            asks(&old)
        );
        assert_eq!(asks(&good), Answer::Go);
    }

    /// It said so itself, because others tried. The login that works here may
    /// be used all the same, and must not wait for an answer nobody gives.
    #[test]
    fn a_login_that_works_is_used_when_the_device_says_one_is_left() {
        let mut book = Book::default();
        book.worked(&key(1), 0);
        book.told = Some(Told { left: 1, at: 0 });
        for turn in [Turn::Question, Turn::Stream, Turn::Now] {
            let answer = view(&book, 5 * MINUTE).ask(&key(1), By::Itself, turn);
            assert_eq!(answer, Answer::Go, "{turn:?}");
        }
        let answer = view(&book, 5 * MINUTE).ask(&key(2), By::Hand, Turn::Question);
        assert!(matches!(answer, Answer::No(_)), "{answer:?}");
    }

    /// A try that was on its way when the device said how many are left, and
    /// was refused afterwards, is not among those it spoke of.
    #[test]
    fn what_was_refused_since_is_taken_off_what_the_device_said() {
        let mut book = Book::default();
        book.told = Some(Told { left: 3, at: 10 });
        assert_eq!(view(&book, 20).tries_left(), Some(3));
        book.tries.push(tried(1, 10, 1, Went::Refused));
        assert_eq!(view(&book, 20).tries_left(), Some(2));
        assert_eq!(
            view(&book, 20).ask(&key(9), By::Hand, Turn::Question),
            Answer::Go
        );
        book.tries.push(tried(2, 15, 1, Went::Unsure));
        assert!(matches!(
            view(&book, 20).ask(&key(9), By::Hand, Turn::Question),
            Answer::No(_)
        ));
    }

    /// Two questions, a stream that opens and a stop, all at once: nobody waits
    /// for the stop, and the questions leave room for the picture.
    #[test]
    fn a_question_leaves_room_for_a_picture_and_a_stop() {
        let mut book = Book::default();
        book.worked(&key(1), 0);
        let question = Went::Open { stream: false };
        book.tries.push(tried(1, 1, 1, question));
        let asks = |book: &Book, now, turn| view(book, now).ask(&key(1), By::Using, turn);
        assert_eq!(asks(&book, 2, Turn::Question), Answer::Wait);
        assert_eq!(asks(&book, 2, Turn::Stream), Answer::Go);
        assert_eq!(asks(&book, 2, Turn::Now), Answer::Go);
        book.tries.push(tried(2, 1, 1, Went::Open { stream: true }));
        assert_eq!(asks(&book, 2, Turn::Stream), Answer::Wait);
        assert_eq!(asks(&book, 2, Turn::Now), Answer::Go);
        // Not a moment ago: then the three could be the lock.
        assert_eq!(asks(&book, 2 * MINUTE, Turn::Now), Answer::Wait);
    }

    /// Everything at once, for days: questions, streams that are asked twice,
    /// two logins, passwords that change at the device while others are on
    /// their way and are typed into the vault right or wrong, stops that
    /// somebody lifts again and again. The device never hears the wrong try
    /// that would lock it. Left out is a password that was given up at the
    /// device and comes back: unanswered tries are forgiven when it works.
    #[test]
    fn whatever_happens_the_last_try_is_never_sent() {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut random = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % below
        };
        for limit in [2_u32, 3, 5, 9] {
            let mut book = Book::default();
            if limit != ASSUMED_TRIES {
                book.lock = Some(Lock {
                    enabled: true,
                    tries: Some(limit),
                    minutes: None,
                    forgets_s: Some(1800),
                    read_at: 0,
                });
            }
            let (mut now, mut next, mut right, mut sent) = (0_i64, 1, 1_u64, 0);
            // Every password by the number of the login, which begins at 0
            // for both entries; 0 is one that never was right.
            let mut typed: Vec<u64> = vec![1, 0];
            let mut vault = [0_u64, 1];
            // What the device counted, by its own clock.
            let mut counted: Vec<i64> = Vec::new();
            for _ in 0..40_000 {
                now += random(20_000) as i64;
                let entry = random(2) as usize;
                let login = Key {
                    credential_id: Some(format!("vault {entry}")),
                    ..key(vault[entry])
                };
                match random(20) {
                    0 if random(3) == 0 => right += 1,
                    0 => {
                        vault[entry] = typed.len() as u64;
                        typed.push(if random(3) > 0 { right } else { 0 });
                    }
                    1 => book
                        .logins
                        .iter_mut()
                        .for_each(|login| login.stopped = false),
                    2 => now += 10 * MINUTE,
                    3..11 => {
                        let stream = random(3) == 0;
                        let turn = if stream { Turn::Stream } else { Turn::Question };
                        let by = [By::Hand, By::Using, By::Itself][random(3) as usize];
                        if view(&book, now).ask(&login, by, turn) != Answer::Go {
                            continue;
                        }
                        sent += 1;
                        let twice = stream && view(&book, now).has_two();
                        book.tries.push(Try {
                            key: login,
                            // Twice: kept where it is not looked at.
                            host: if twice { "twice" } else { "once" }.into(),
                            ..tried(next, now, 0, Went::Open { stream })
                        });
                        next += 1;
                    }
                    _ => {
                        let open: Vec<u64> = book
                            .tries
                            .iter()
                            .filter(|t| is_open(t))
                            .map(|t| t.id)
                            .collect();
                        if open.is_empty() {
                            continue;
                        }
                        let id = open[random(open.len() as u64) as usize];
                        let at = book.tries.iter().position(|t| t.id == id).unwrap();
                        let ended = book.tries[at].clone();
                        if typed[ended.key.version as usize] == right {
                            book.tries.remove(at);
                            book.worked(&ended.key, now);
                            continue;
                        }
                        counted.push(now);
                        (book.tries[at].went, book.tries[at].at) = (Went::Refused, now);
                        if ended.host == "twice" {
                            counted.push(now);
                            next += 1;
                            book.tries.push(Try {
                                key: ended.key.clone(),
                                ..tried(next, now, 0, Went::Unsure)
                            });
                            next += 1;
                        }
                        // Now and then nobody hears the answer.
                        if random(4) == 0 {
                            book.tries[at].went = Went::Unsure;
                        } else {
                            book.refused(&ended.key, Word::RefusedOrLocked, now);
                        }
                    }
                }
                prune(&mut book, now);
                counted.retain(|at| at + 30 * MINUTE > now);
                assert!(
                    (counted.len() as u32) < limit,
                    "{counted:?} at {now} with {limit}: {book:#?}"
                );
            }
            assert!(sent > 1_000, "only {sent} were sent with {limit}");
        }
    }

    /// The program ran with a clock that was ahead, and was started again with
    /// the right one.
    #[test]
    fn a_try_from_tomorrow_counts_from_now() {
        let mut book = Book::default();
        book.worked(&key(1), 900 * MINUTE);
        book.tries.push(tried(1, 900 * MINUTE, 2, Went::Refused));
        book.locked_until = Some(i64::MAX);
        not_from_tomorrow(&mut book, MINUTE);
        assert_eq!(book.tries[0].at, MINUTE);
        assert_eq!(book.logins[0].worked_at, Some(MINUTE));
        assert_eq!(book.locked_until, Some((24 * 60 + 1) * MINUTE));
    }

    #[test]
    fn only_a_name_with_a_number_in_it_names_one_device() {
        for one in [
            "Login to 4F0A1B2C3D4E5F60",
            "DS-2CD2143G0-I20190101AAWRD12345678",
        ] {
            assert!(names_one_device(one), "{one}");
        }
        for many in [
            "IP Camera",
            "ONVIF",
            "Streaming Server",
            "RTSP 2024",
            "iPC100",
        ] {
            assert!(!names_one_device(many), "{many}");
        }
    }
}
