use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::app::App;
use crate::logins::By;
use crate::model::Device;
use crate::stream::testkit::*;

/// A camera that was signed in to once, and then shows another certificate.
async fn changed() -> (App, Fake, Device, String, String) {
    let app = app();
    let fake = Fake::start(Ways::default()).await;
    let login = credential(&app, "cameras", PASSWORD).await;
    let device = device(&app, "gate", "uniview_camera", Some(&login)).await;
    let tried = by_hand(&app, &fake, &device, json!({})).await.unwrap();
    let first = tried["certificate"]["sha256"].as_str().unwrap().to_string();
    fake.changes_its_certificate();
    until(|| fake.open_connections() == 0).await;
    (app, fake, device, login, first)
}

async fn rpc(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params).await.unwrap()
}

#[tokio::test]
async fn another_certificate_stops_every_sign_in() {
    let (app, fake, device, login, first) = changed().await;
    let mut events = app.subscribe();
    let asked = fake.heard().len();
    let mut errors = vec![
        poll(&app, &fake, &device, &login).await.err().unwrap(),
        watch(&app, &fake, &device, &login, By::Using)
            .await
            .err()
            .unwrap(),
    ];
    for more in [json!({}), json!({"way": "onvif"}), json!({"way": "rtsp"})] {
        errors.push(by_hand(&app, &fake, &device, more).await.unwrap_err());
    }
    for err in &errors {
        assert_eq!(
            (err.code, reason(err)),
            ("certificate", "certificate"),
            "{err:?}"
        );
        assert!(err.message.contains("Settings → Security"));
    }
    assert_eq!(fake.heard().len(), asked, "not even a question went there");
    assert_eq!(fake.camera().asked().len(), 0);

    // Everybody hears it, with both of them, and the trail has one entry.
    let event = std::iter::from_fn(|| events.try_recv().ok())
        .find(|event| event.topic == "connect.certificate_changed")
        .expect("it is announced");
    assert_eq!(event.payload["known"]["sha256"], first);
    let shown = event.payload["presented"]["sha256"].as_str().unwrap();
    assert_ne!(shown, first);
    assert_eq!(
        event.payload["presented"]["subject"],
        "CN=rcgen self signed cert"
    );
    let audit = rpc(&app, "audit.list", json!({"text": "certificate_changed"})).await;
    assert_eq!(audit["entries"].as_array().unwrap().len(), 1, "{audit}");

    let refused = rpc(&app, "certificates.refused", json!({})).await;
    assert_eq!(refused.as_array().unwrap().len(), 1);
    assert_eq!(
        (&refused[0]["device_id"], &refused[0]["presented"]["sha256"]),
        (&json!(device.id), &json!(shown))
    );
    // It is no refusal of the login.
    let now = state_of(&app, &device).await;
    assert_eq!((&now["word"], &now["tries"]), (&json!("worked"), &json!(0)));
}

/// Whoever stands in between could open any port: one nobody has seen before
/// is not taken for the device while the other is undecided.
#[tokio::test]
async fn a_new_port_is_not_taken_for_the_device_while_somebody_has_to_decide() {
    let (app, fake, device, login, _) = changed().await;
    poll(&app, &fake, &device, &login).await.err().unwrap();
    let other = Fake::start(Ways::default()).await;
    let err = by_hand(&app, &other, &device, json!({})).await.unwrap_err();
    assert_eq!((err.code, reason(&err)), ("certificate", "certificate"));
    assert_eq!(err.details.unwrap()["port"], fake.port());
    assert_eq!(other.heard().len(), 0);
    let list = rpc(&app, "certificates.list", json!({})).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    rpc(&app, "certificates.forget", json!({"device_id": device.id})).await;
    let tried = by_hand(&app, &other, &device, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "worked");
}

#[tokio::test]
async fn exactly_the_certificate_that_was_looked_at_is_trusted() {
    let (app, fake, device, login, _) = changed().await;
    poll(&app, &fake, &device, &login).await.err().unwrap();
    let seen = rpc(&app, "certificates.refused", json!({})).await[0]["presented"]["sha256"].clone();
    // It shows a third one while a person compares the second.
    fake.changes_its_certificate();
    poll(&app, &fake, &device, &login).await.err().unwrap();
    let trust =
        |sha256: &Value| json!({"device_id": device.id, "port": fake.port(), "sha256": sha256});
    let err = app
        .rpc("certificates.trust", trust(&seen))
        .await
        .unwrap_err();
    assert_eq!(err.code, "conflict");

    let now = rpc(&app, "certificates.refused", json!({})).await[0]["presented"]["sha256"].clone();
    assert_ne!(now, seen);
    let trusted = rpc(&app, "certificates.trust", trust(&now)).await;
    assert_eq!(trusted["sha256"], now);
    poll(&app, &fake, &device, &login).await.unwrap();
    assert_eq!(
        rpc(&app, "certificates.refused", json!({})).await,
        json!([])
    );
    let list = rpc(
        &app,
        "certificates.list",
        json!({"device_ids": [device.id]}),
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["sha256"], now);
    let audit = rpc(&app, "audit.list", json!({"text": "certificate.trust"})).await;
    assert_eq!(audit["entries"].as_array().unwrap().len(), 1);

    // Nothing waits any more, so there is nothing to trust.
    let err = app
        .rpc("certificates.trust", trust(&now))
        .await
        .unwrap_err();
    assert_eq!(err.code, "not_found");
}

#[tokio::test]
async fn a_forgotten_certificate_is_learned_anew() {
    let (app, fake, device, login, first) = changed().await;
    poll(&app, &fake, &device, &login).await.err().unwrap();
    let gone = rpc(&app, "certificates.forget", json!({"device_id": device.id})).await;
    assert_eq!(gone["forgotten"], 1);
    poll(&app, &fake, &device, &login).await.unwrap();
    let list = rpc(&app, "certificates.list", json!({})).await;
    assert_ne!(list[0]["sha256"], first);
    assert!(list[0]["until"].as_i64().unwrap() > list[0]["first_seen"].as_i64().unwrap());
}

/// An entry that goes away with its device, or the next one at that place
/// would be refused for a reason nobody can see.
#[tokio::test]
async fn a_removed_device_takes_its_certificates_with_it() {
    let (app, fake, device, login, _) = changed().await;
    poll(&app, &fake, &device, &login).await.err().unwrap();
    rpc(&app, "devices.delete", json!({"ids": [device.id]})).await;
    assert_eq!(rpc(&app, "certificates.list", json!({})).await, json!([]));
    assert_eq!(
        rpc(&app, "certificates.refused", json!({})).await,
        json!([])
    );
}

/// A stranger's words: they come out of a certificate anybody can make.
#[test]
fn what_is_no_certificate_says_so_and_has_a_fingerprint() {
    let read = super::Presented::read(b"nothing of the kind");
    assert_eq!((read.subject, read.issuer, read.until), (None, None, None));
    assert_eq!(read.sha256.len(), 32 * 3 - 1);
    assert_eq!(
        super::clean(&"a\u{1b}[31m\n".repeat(200)).len(),
        super::MAX_NAME
    );
}
