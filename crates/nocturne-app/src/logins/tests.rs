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
