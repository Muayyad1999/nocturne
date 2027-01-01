//! Who may change a camera or a recorder: one part of the program, and that is
//! a matter of how it is built and not of who behaves.

use std::panic::{AssertUnwindSafe, catch_unwind};

use nocturne_app::change_key::ChangeKey;
use nocturne_suite::{AppBuilder, AppConfig};

/// What an `init` does that wants to change devices.
fn takes_the_key(builder: &mut AppBuilder) -> ChangeKey {
    builder.change_key()
}

/// The first of the two stands for the change engine, which takes the key once
/// it can change a camera. Until then the assembled application must not hold
/// it, and that no other feature helped itself to it is half of this test.
#[tokio::test]
async fn the_change_key_is_given_once() {
    let mut builder = AppBuilder::new(AppConfig::in_memory()).expect("an in-memory app");
    nocturne_suite::init(&mut builder);
    let _engine = takes_the_key(&mut builder);
    let second = catch_unwind(AssertUnwindSafe(|| takes_the_key(&mut builder)));
    let why = second.expect_err("a program with two holders must not start");
    let why = why.downcast_ref::<&str>().copied().unwrap_or_default();
    assert!(why.contains("only the change engine"), "{why}");
}
