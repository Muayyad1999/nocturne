//! Papers while nobody knows for sure what day it is. There is one clock in a
//! process, so this file holds one test.

mod common;

use common::Isp;
use nocturne_app::testing::{builder_closed_for, confirm_clock};
use nocturne_app::util;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;

fn about_the_clock(refused: nocturne_app::AppError, what: &str) {
    assert_eq!(refused.code, "conflict", "{what}: {refused}");
    assert_eq!(
        refused.details.as_ref().expect("details")["clock"]["doubt"],
        json!("ahead"),
        "{what}: {refused}"
    );
    assert!(refused.message.contains("type the date"), "{refused}");
}

#[tokio::test]
async fn a_paper_wants_its_date_typed_while_the_clock_is_in_doubt_and_a_refusal_uses_no_number() {
    let dir = tempfile::tempdir().unwrap();
    // Two years behind by its own count: the year of an invoice's number is
    // then another one as well.
    let isp = Isp::start_with(builder_closed_for(dir.path(), 730), false, &[]).await;
    let counted = util::now_ms();
    let jane = isp.customer("Jane", "USD", json!({})).await;
    let home = isp.tariff("Home", 1, "flat", 3_000, "USD", "monthly").await;

    // A plan: not without a day, and with the one that was typed.
    let plan = json!({"customer_id": jane, "tariff_id": home});
    let refused = isp.err("isp.subscription.create", plan).await;
    about_the_clock(refused, "a plan sold today");
    let sold = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": jane, "tariff_id": home, "started_at": counted - 90 * DAY}),
        )
        .await["subscription"]["id"]
        .clone();
    about_the_clock(
        isp.err("isp.subscription.amend", json!({"id": sold, "mbit": 2}))
            .await,
        "new terms from today",
    );
    about_the_clock(
        isp.err("isp.subscription.end", json!({"id": sold})).await,
        "a plan that ends today",
    );
    about_the_clock(
        isp.err(
            "isp.customer.state",
            json!({"id": jane, "state": "cancelled"}),
        )
        .await,
        "a customer who left today",
    );
    assert_eq!(
        isp.ok("isp.customer.get", json!({"id": jane})).await["customer"]["state"],
        "active"
    );

    // Money in, and money let go.
    let dollars = json!({"currency": "USD", "minor": 500});
    let payment = json!({"customer_id": jane, "method": "cash", "amount": dollars});
    about_the_clock(
        isp.err("isp.payment.record", payment.clone()).await,
        "a payment of today",
    );
    let credit = json!({"customer_id": jane, "amount": dollars, "reason": "an outage"});
    about_the_clock(
        isp.err("isp.credit.issue", credit.clone()).await,
        "a credit note of today",
    );
    let mut dated = payment;
    dated["at"] = json!(counted - DAY);
    isp.ok("isp.payment.record", dated).await;
    let mut dated = credit;
    dated["at"] = json!(counted - DAY);
    isp.ok("isp.credit.issue", dated).await;

    // An invoice: refused without a date, and with one that has not come by
    // a count that may itself be what is wrong.
    let draft = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": jane, "period_start": counted - 90 * DAY,
                   "period_end": counted - 60 * DAY}),
        )
        .await["invoice"]["id"]
        .clone();
    about_the_clock(
        isp.err("isp.invoice.issue", json!({"id": draft})).await,
        "an invoice of today",
    );
    let later = isp
        .err(
            "isp.invoice.issue",
            json!({"id": draft, "issued_at": counted + 30 * DAY}),
        )
        .await;
    assert_eq!(later.code, "conflict", "{later}");

    confirm_clock(&isp.app).await;
    let issued = isp.ok("isp.invoice.issue", json!({"id": draft})).await;
    let number = issued["number"].as_str().expect("a number");
    assert!(
        number.ends_with("0001"),
        "the refusals used up a number: {number}"
    );
    assert!((issued["issued_at"].as_i64().unwrap() - util::now_ms()).abs() < 60_000);
    assert_ne!(issued["due_at"], Value::Null);
}
