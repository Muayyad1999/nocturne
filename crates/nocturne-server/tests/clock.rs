//! The server's own certificate while the computer's clock is wrong. There is
//! one clock in a process, so this file holds one test.

use nocturne_server::tls;

#[tokio::test]
async fn a_certificate_browsers_trust_is_kept_while_the_clock_is_in_doubt() {
    let dir = tempfile::tempdir().unwrap();
    // The computer says that nine years have gone by since the last run.
    let app = nocturne_app::testing::builder_closed_for(dir.path(), 9 * 365).build();
    assert!(nocturne_app::clock::believed().is_err());

    let here = "127.0.0.1".parse().unwrap();
    let made = tls::self_signed(dir.path(), here).unwrap();
    assert!(made.created);
    let again = tls::self_signed(dir.path(), here).unwrap();
    assert!(
        !again.created,
        "by the computer's clock it ran out years ago, and that clock is not believed"
    );
    assert_eq!(made.fingerprint, again.fingerprint);

    // Once the date is confirmed it has run out indeed.
    nocturne_app::testing::confirm_clock(&app).await;
    assert!(tls::self_signed(dir.path(), here).unwrap().created);
}
