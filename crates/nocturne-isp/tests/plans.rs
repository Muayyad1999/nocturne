//! The life of a plan: sold, moved to another tariff, ended on a day that was
//! or is still to come, and taken back. And the account around it: suspended,
//! cancelled and active again, each with what the book says and what nothing
//! here did on the router.

mod common;

use chrono::NaiveDate;
use common::{Isp, list};
use nocturne_isp::calendar::{Calendar, DAY_MS, day_text, month_of};
use serde_json::{Value, json};

fn utc() -> Calendar {
    Calendar::stored(0)
}

/// So many days from today, as a caller writes a date.
fn in_days(days: i64) -> String {
    day_text(utc().day(nocturne_app::util::now_ms()) + days)
}

fn midnight(day: &str) -> i64 {
    day.parse::<NaiveDate>()
        .expect("a date")
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_utc()
        .timestamp_millis()
}

fn iqd(minor: i64) -> Value {
    json!({"currency": "IQD", "minor": minor})
}

/// The state, the first day and the last day of each plan, newest first.
async fn plans(isp: &Isp, customer: &str) -> Vec<(String, String, Option<String>)> {
    list(
        &isp.ok("isp.subscriptions", json!({"customer_id": customer}))
            .await,
    )
    .iter()
    .map(|row| {
        let text = |key: &str| row[key].as_str().map(str::to_string);
        (
            text("state").expect("a state"),
            text("first_day").expect("a first day"),
            text("last_day"),
        )
    })
    .collect()
}

fn active(first: &str, last: Option<&str>) -> (String, String, Option<String>) {
    (
        "active".to_string(),
        first.to_string(),
        last.map(str::to_string),
    )
}

fn ended(first: &str, last: Option<&str>) -> (String, String, Option<String>) {
    (
        "ended".to_string(),
        first.to_string(),
        last.map(str::to_string),
    )
}

async fn sold(isp: &Isp, customer: &str, tariff: &str, first_day: &str) -> String {
    isp.ok(
        "isp.subscription.create",
        json!({"customer_id": customer, "tariff_id": tariff, "first_day": first_day}),
    )
    .await["subscription"]["id"]
        .as_str()
        .expect("an id")
        .to_string()
}

fn warnings(result: &Value) -> String {
    list(&result["warnings"])
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(" | ")
}

// ------------------------------------------------------------------- ending

/// The dialog asks for a last day and a reason, and the final bill is there
/// to be made at once: the engine says which days it is for.
#[tokio::test]
async fn a_plan_ended_with_its_last_day_says_what_is_left_to_bill() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("نور للاتصالات", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-01-01").await;
    isp.ok(
        "isp.invoice.draft",
        json!({"customer_id": customer, "first_day": "2025-01-01", "last_day": "2025-11-30"}),
    )
    .await;
    let done = isp
        .ok(
            "isp.subscription.end",
            json!({"id": plan, "last_day": "2025-12-20", "reason": "moved to Duhok"}),
        )
        .await;
    assert_eq!(done["state"], json!("ended"));
    assert_eq!(done["end_reason"], json!("moved to Duhok"));
    assert_eq!(done["closing"]["last_day"], json!("2025-12-20"));
    let unbilled = &done["closing"]["unbilled"];
    assert_eq!(
        (
            &unbilled["first_day"],
            &unbilled["last_day"],
            &unbilled["days"]
        ),
        (&json!("2025-12-01"), &json!("2025-12-20"), &json!(20)),
        "{done:#}"
    );
    assert_eq!(
        plans(&isp, &customer).await,
        [ended("2025-01-01", Some("2025-12-20"))]
    );
    // What it says is what a final bill is for.
    let last = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "first_day": unbilled["first_day"],
                   "last_day": unbilled["last_day"]}),
        )
        .await;
    assert_eq!(
        last["invoice"]["total"]["minor"],
        json!(22_581),
        "35,000 times 20 over 31"
    );
    let after = isp.ok("isp.customer.get", json!({"id": customer})).await;
    assert!(after["billing"]["unbilled"].is_null(), "{after:#}");

    // The reason is the customer's business: in the entry, not in its line.
    let entry = isp
        .audit_entries()
        .into_iter()
        .find(|entry| entry.source == "isp.subscription.end")
        .expect("the end is audited");
    assert!(entry.message.contains("2025-12-20"), "{}", entry.message);
    assert!(!entry.message.contains("Duhok"), "{}", entry.message);
    let detail = serde_json::to_string(&entry.body).expect("the detail");
    assert!(detail.contains("moved to Duhok"), "{detail}");
}

/// A year paid in advance and ended after a quarter of it: the bill charged
/// for days that never came, and what they are worth is worked out for the
/// credit note somebody may write.
#[tokio::test]
async fn a_plan_that_ends_before_it_was_paid_to_names_the_bill_and_the_days() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Hero Tailor", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Year 30", 30, "flat", 365_000, "IQD", "yearly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-01-01").await;
    let year = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "first_day": "2025-01-01",
                   "last_day": "2025-12-31"}),
        )
        .await;
    let issued = isp
        .ok("isp.invoice.issue", json!({"id": year["invoice"]["id"]}))
        .await;
    let done = isp
        .ok(
            "isp.subscription.end",
            json!({"id": plan, "last_day": "2025-04-02"}),
        )
        .await;
    assert!(done["closing"]["unbilled"].is_null(), "{done:#}");
    let beyond = &done["closing"]["beyond"][0];
    assert_eq!(
        (
            &beyond["first_day"],
            &beyond["days"],
            &beyond["amount"]["minor"],
            &beyond["invoice"]["number"]
        ),
        (
            &json!("2025-04-03"),
            &json!(273),
            &json!(273_000),
            &issued["number"]
        ),
        "{done:#}"
    );
    // Worked out and not written: the bill is what it was.
    let read = isp.ok("isp.invoice.get", json!({"id": issued["id"]})).await;
    assert_eq!(read["outstanding"]["minor"], json!(365_000));
    assert!(list(&isp.ok("isp.credits", json!({})).await).is_empty());
}

/// "They leave on the 31st" is said before the 31st. Until then they have the
/// plan, and what was said can be changed or taken back.
#[tokio::test]
async fn a_last_day_that_is_still_to_come_can_be_moved_and_taken_back() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Leaving Soon", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = in_days(-40);
    let plan = sold(&isp, &customer, &tariff, &first).await;
    let end = |last_day: String| json!({"id": plan, "last_day": last_day});
    let done = isp.ok("isp.subscription.end", end(in_days(6))).await;
    assert_eq!(done["state"], json!("active"), "it has not ended yet");
    assert_eq!(
        plans(&isp, &customer).await,
        [active(&first, Some(&in_days(6)))]
    );
    // The megabits are still sold and the tariff is still in use.
    let summary = isp.ok("isp.summary", json!({})).await;
    assert_eq!(
        (&summary["subscriptions_active"], &summary["sold_mbit"]),
        (&json!(1), &json!(50))
    );
    let err = isp.err("isp.tariff.delete", json!({"id": tariff})).await;
    assert!(
        err.message.contains("End their subscriptions"),
        "{}",
        err.message
    );
    // Moved a day, then taken back: it goes on as if nothing had been said.
    isp.ok("isp.subscription.end", end(in_days(7))).await;
    assert_eq!(
        plans(&isp, &customer).await,
        [active(&first, Some(&in_days(7)))]
    );
    let back = isp
        .ok("isp.subscription.end", json!({"id": plan, "undo": true}))
        .await;
    assert!(back["ended_at"].is_null(), "{back:#}");
    assert_eq!(plans(&isp, &customer).await, [active(&first, None)]);
    let err = isp
        .err("isp.subscription.end", json!({"id": plan, "undo": true}))
        .await;
    assert_eq!(err.code, "conflict", "there is no end left to take back");
}

/// Ended on the wrong customer, or a week too early: the end is taken back
/// even after it came, because the days since are on no bill.
#[tokio::test]
async fn an_end_that_was_a_mistake_is_taken_back_after_it_came() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Not Him", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = in_days(-40);
    let plan = sold(&isp, &customer, &tariff, &first).await;
    isp.ok(
        "isp.subscription.end",
        json!({"id": plan, "last_day": in_days(-10)}),
    )
    .await;
    // Ending it a second time is refused, and says when it ended.
    let err = isp
        .err(
            "isp.subscription.end",
            json!({"id": plan, "last_day": in_days(-5)}),
        )
        .await;
    assert_eq!(err.code, "conflict");
    assert!(err.message.contains(&in_days(-10)), "{}", err.message);
    isp.ok("isp.subscription.end", json!({"id": plan, "undo": true}))
        .await;
    assert_eq!(plans(&isp, &customer).await, [active(&first, None)]);

    // Another plan was sold meanwhile: both are charged, and that is said.
    isp.ok(
        "isp.subscription.end",
        json!({"id": plan, "last_day": in_days(-10)}),
    )
    .await;
    sold(&isp, &customer, &tariff, &in_days(-9)).await;
    let back = isp
        .ok("isp.subscription.end", json!({"id": plan, "undo": true}))
        .await;
    assert!(
        warnings(&back).contains("both are charged"),
        "{}",
        warnings(&back)
    );
}

#[tokio::test]
async fn today_as_the_last_day_is_charged_whole_and_ends_the_plan_at_once() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Gone Today", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = in_days(-3);
    let plan = sold(&isp, &customer, &tariff, &first).await;
    let done = isp
        .ok(
            "isp.subscription.end",
            json!({"id": plan, "last_day": in_days(0)}),
        )
        .await;
    assert_eq!(done["state"], json!("ended"));
    assert_eq!(done["closing"]["last_day"], json!(in_days(0)));
    // So the tariff can be put away now and not after midnight.
    isp.ok("isp.tariff.delete", json!({"id": tariff})).await;
}

#[tokio::test]
async fn a_last_day_before_the_first_is_refused_and_says_which_day_that_was() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Back To Front", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-12-08").await;
    let err = isp
        .err(
            "isp.subscription.end",
            json!({"id": plan, "last_day": "2025-12-07"}),
        )
        .await;
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("2025-12-08"), "{}", err.message);
    // The first day itself is a plan that ran for a day.
    let done = isp
        .ok(
            "isp.subscription.end",
            json!({"id": plan, "last_day": "2025-12-08"}),
        )
        .await;
    assert_eq!(
        (&done["closing"]["first_day"], &done["closing"]["last_day"]),
        (&json!("2025-12-08"), &json!("2025-12-08"))
    );
    // Two answers to one question are not guessed between.
    for both in [
        json!({"id": plan, "last_day": "2025-12-09", "ended_at": 0}),
        json!({"id": plan, "last_day": "2025-12-09", "undo": true}),
        json!({"id": plan, "last_dya": "2025-12-09"}),
    ] {
        assert_eq!(
            isp.err("isp.subscription.end", both.clone()).await.code,
            "invalid",
            "{both}"
        );
    }
}

// ----------------------------------------------------------------- amending

/// "Move him to the 100" is one choice on a screen: the tariff's name, its
/// megabits and its price come together, and any of them may still be agreed
/// otherwise.
#[tokio::test]
async fn an_amendment_can_start_from_another_tariff_and_take_all_of_it() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Upgraded", "IQD", json!({})).await;
    let fifty = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let hundred = isp
        .tariff("Home 100", 100, "flat", 60_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &fifty, "2025-01-01").await;
    let moved = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": plan, "tariff_id": hundred, "first_day": "2025-12-11"}),
        )
        .await;
    let new = &moved["subscription"];
    assert_eq!(
        (
            &new["tariff_name"],
            &new["tariff_id"],
            &new["mbit"],
            &new["price"]["minor"]
        ),
        (
            &json!("Home 100"),
            &json!(hundred),
            &json!(100),
            &json!(60_000)
        )
    );
    // It is his plan's name on the bill, not the one he left.
    let invoice = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    let lines = list(&invoice["invoice"]["lines"]);
    assert_eq!(
        lines
            .iter()
            .map(|line| (&line["tariff_name"], &line["amount"]["minor"]))
            .collect::<Vec<_>>(),
        [
            (&json!("Home 50"), &json!(11_290)),
            (&json!("Home 100"), &json!(40_645))
        ],
        "ten days of one and twenty-one of the other"
    );
    // The same move at a price agreed over the telephone, and by the year.
    let id = new["id"].clone();
    let agreed = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": id, "tariff_id": hundred, "price": iqd(600_000), "period": "yearly",
                   "first_day": "2026-01-01"}),
        )
        .await;
    assert_eq!(
        (
            &agreed["subscription"]["price"]["minor"],
            &agreed["subscription"]["period"],
            &agreed["subscription"]["mbit"]
        ),
        (&json!(600_000), &json!("yearly"), &json!(100))
    );
}

#[tokio::test]
async fn an_amendment_that_would_mislead_or_change_nothing_is_refused() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Refused", "IQD", json!({})).await;
    let fifty = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let dollars = isp
        .tariff("Dollar 50", 50, "flat", 2_500, "USD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &fifty, "2025-01-01").await;
    for (asked, said) in [
        (json!({}), "changes the megabits, the price or both"),
        (json!({"tariff_id": dollars}), "Nothing here converts"),
        (json!({"tariff_id": fifty}), "nothing to amend"),
        (json!({"mbit": 50}), "nothing to amend"),
        // 35,000 for a year is not what 35,000 for a month was agreed as.
        (json!({"period": "yearly"}), "needs its price said again"),
        (json!({"unit": "per_mbit"}), "needs its price said again"),
        (json!({"mbit": 60, "first_day": "2024-12-31"}), "2025-01-01"),
        (
            json!({"mbit": 60, "first_day": "2025-12-01", "from_at": 0}),
            "once",
        ),
    ] {
        let mut params = asked.clone();
        params["id"] = json!(plan);
        let err = isp.err("isp.subscription.amend", params).await;
        assert_eq!(err.code, "invalid", "{asked}");
        assert!(err.message.contains(said), "{asked}: {}", err.message);
    }
    assert_eq!(
        isp.err(
            "isp.subscription.amend",
            json!({"id": plan, "tariff_id": "nobody's"}),
        )
        .await
        .code,
        "not_found"
    );
    assert_eq!(plans(&isp, &customer).await, [active("2025-01-01", None)]);
}

/// December was billed at the old price when the price changed on the 11th.
/// The bill stands, and whoever changed the price is told so.
#[tokio::test]
async fn new_terms_over_days_that_are_billed_say_which_bill_charged_the_old_ones() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Too Late", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-01-01").await;
    let invoice = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    let issued = isp
        .ok("isp.invoice.issue", json!({"id": invoice["invoice"]["id"]}))
        .await;
    let amended = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": plan, "price": iqd(40_000), "first_day": "2025-12-11"}),
        )
        .await;
    let said = warnings(&amended);
    assert!(
        said.contains(issued["number"].as_str().expect("a number"))
            && said.contains("2025-12-11 to 2025-12-31"),
        "{said}"
    );
    // The new price is charged from the first day that is on no bill.
    let january = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2026-01"}),
        )
        .await;
    assert_eq!(january["invoice"]["total"]["minor"], json!(40_000));
    assert_eq!(
        isp.err(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await
        .code,
        "conflict"
    );
}

/// New terms from the first of next month, and then the customer leaves on
/// the 20th of this one: what was to follow is not left behind to bill them
/// again.
#[tokio::test]
async fn ending_a_plan_takes_back_the_terms_that_were_to_follow_it() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Changed And Left", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = in_days(-40);
    let plan = sold(&isp, &customer, &tariff, &first).await;
    let pending = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": plan, "mbit": 100, "first_day": in_days(8)}),
        )
        .await["subscription"]["id"]
        .clone();
    // Until they begin, the old terms are the ones in force.
    assert_eq!(
        plans(&isp, &customer).await,
        [active(&in_days(8), None), active(&first, Some(&in_days(7)))]
    );
    // A last day beyond the change is the new terms' to have.
    let err = isp
        .err(
            "isp.subscription.end",
            json!({"id": plan, "last_day": in_days(9)}),
        )
        .await;
    assert_eq!(err.code, "conflict");
    let done = isp
        .ok(
            "isp.subscription.end",
            json!({"id": plan, "last_day": in_days(2)}),
        )
        .await;
    assert_eq!(done["taken_back"][0]["id"], pending, "{done:#}");
    assert_eq!(
        plans(&isp, &customer).await,
        [ended(&in_days(8), None), active(&first, Some(&in_days(2)))]
    );
}

/// "He stays on the 50 after all", said before the change begins.
#[tokio::test]
async fn a_change_that_has_not_begun_is_taken_back_and_the_old_terms_go_on() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Stays After All", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = in_days(-40);
    let plan = sold(&isp, &customer, &tariff, &first).await;
    let change = json!({"id": plan, "mbit": 100, "first_day": in_days(8)});
    let pending =
        isp.ok("isp.subscription.amend", change.clone()).await["subscription"]["id"].clone();
    let back = isp
        .ok("isp.subscription.end", json!({"id": plan, "undo": true}))
        .await;
    assert_eq!(back["taken_back"][0]["id"], pending);
    // The row of the change says why it never came: the plan did not end.
    assert_eq!(
        back["taken_back"][0]["end_reason"],
        json!("the plan went on as it was before these terms began")
    );
    assert_eq!(
        plans(&isp, &customer).await,
        [ended(&in_days(8), None), active(&first, None)]
    );
    // Asked for the plans in force, the list leaves the one out that never
    // was, although the day it was to begin is still to come.
    for (state, expected) in [("active", json!(plan)), ("ended", pending.clone())] {
        let listed = isp
            .ok(
                "isp.subscriptions",
                json!({"customer_id": customer, "state": state}),
            )
            .await;
        assert_eq!(
            list(&listed)
                .iter()
                .map(|row| row["id"].clone())
                .collect::<Vec<_>>(),
            [expected],
            "{state}"
        );
    }
    // The change that was taken back is not in force again beside them.
    let err = isp
        .err("isp.subscription.end", json!({"id": pending, "undo": true}))
        .await;
    assert_eq!(err.code, "conflict", "{}", err.message);
    // And ended on its own, the change says that the old terms still stop
    // where it was to begin.
    let pending = isp.ok("isp.subscription.amend", change).await["subscription"]["id"].clone();
    let done = isp.ok("isp.subscription.end", json!({"id": pending})).await;
    assert!(
        warnings(&done).contains(&in_days(7)),
        "nobody is told that the plan ends: {}",
        warnings(&done)
    );
    // Terms that did begin are the plan now, and the old ones do not come
    // back in their place.
    let current = isp
        .ok("isp.subscription.end", json!({"id": plan, "undo": true}))
        .await["id"]
        .clone();
    isp.ok(
        "isp.subscription.amend",
        json!({"id": current, "mbit": 100, "first_day": in_days(-1)}),
    )
    .await;
    let err = isp
        .err("isp.subscription.end", json!({"id": current, "undo": true}))
        .await;
    assert_eq!(err.code, "conflict");
    assert!(err.message.contains(&in_days(-1)), "{}", err.message);
    // Today is such a day: it is the new terms' from its first hour.
    let other = sold(&isp, &customer, &tariff, &first).await;
    isp.ok(
        "isp.subscription.amend",
        json!({"id": other, "mbit": 100, "first_day": in_days(0)}),
    )
    .await;
    let err = isp
        .err("isp.subscription.end", json!({"id": other, "undo": true}))
        .await;
    assert_eq!(err.code, "conflict", "{}", err.message);
}

/// A plan that was to stop on a day stops then on its new terms too.
#[tokio::test]
async fn an_end_that_was_named_stands_when_the_terms_are_amended_before_it() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Last Month Faster", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = in_days(-40);
    let plan = sold(&isp, &customer, &tariff, &first).await;
    isp.ok(
        "isp.subscription.end",
        json!({"id": plan, "last_day": in_days(20), "reason": "moving"}),
    )
    .await;
    isp.ok(
        "isp.subscription.amend",
        json!({"id": plan, "mbit": 100, "first_day": in_days(5)}),
    )
    .await;
    assert_eq!(
        plans(&isp, &customer).await,
        [
            active(&in_days(5), Some(&in_days(20))),
            active(&first, Some(&in_days(4)))
        ]
    );
}

// ------------------------------------------------------------------ selling

#[tokio::test]
async fn a_plan_sold_from_the_last_day_of_another_says_that_the_day_is_charged_twice() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Two In A Day", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 31_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-01-01").await;
    isp.ok(
        "isp.subscription.end",
        json!({"id": plan, "last_day": "2025-12-11"}),
    )
    .await;
    let again = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": customer, "tariff_id": tariff, "first_day": "2025-12-11"}),
        )
        .await;
    assert!(
        warnings(&again).contains("2025-12-11 is the last day of Home 50"),
        "{}",
        warnings(&again)
    );
    // Because that is what the bill then says.
    let invoice = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(invoice["invoice"]["total"]["minor"], json!(32_000));
}

/// A customer who came over from the paper book with a first day last year:
/// their old months are not proposed as if nobody had ever paid them.
#[tokio::test]
async fn a_plan_entered_late_is_proposed_from_the_month_it_was_entered_in() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("From The Book", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let saved = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": customer, "tariff_id": tariff, "first_day": "2023-04-10"}),
        )
        .await;
    let today = utc().day(nocturne_app::util::now_ms());
    let month = day_text(month_of(today).expect("this month").first);
    assert!(
        warnings(&saved).contains(&format!("from {month} on")),
        "{}",
        warnings(&saved)
    );
    let read = isp.ok("isp.customer.get", json!({"id": customer})).await;
    assert_eq!(read["billing"]["unbilled"]["first_day"], json!(month));
    // Any month can still be asked for by name.
    let april = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2023-04"}),
        )
        .await;
    assert_eq!(
        april["invoice"]["total"]["minor"],
        json!(24_500),
        "35,000 times 21 over 30"
    );
}

/// The office hears of a line after it has gone: the whole of it lies before
/// the month it is entered in, so nothing proposes a bill — and nothing says
/// that it was billed.
#[tokio::test]
async fn a_plan_that_was_over_before_it_was_entered_is_not_called_billed() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Heard Of Late", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-11-01").await;
    let done = isp
        .ok(
            "isp.subscription.end",
            json!({"id": plan, "last_day": "2025-11-30"}),
        )
        .await;
    assert!(done["closing"]["unbilled"].is_null(), "{done:#}");
    assert_eq!(done["closing"]["billed_to"], Value::Null, "{done:#}");
    assert!(
        done["closing"]
            .as_object()
            .expect("a closing")
            .contains_key("billed_to"),
        "unknown to the screen is not the same as not billed: {done:#}"
    );
    // Whoever says it was not billed on paper makes the bill, by its days.
    let bill = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "first_day": "2025-11-01", "last_day": "2025-11-30"}),
        )
        .await;
    assert_eq!(bill["invoice"]["total"]["minor"], json!(35_000));
    let read = isp.ok("isp.customer.get", json!({"id": customer})).await;
    assert_eq!(
        read["billing"]["plans"][0]["billed_to"],
        json!("2025-11-30")
    );
}

// -------------------------------------------------------------- the account

/// Each change of an account leaves something else to go and look at, and
/// none of them did anything on the router.
#[tokio::test]
async fn each_state_of_an_account_says_what_the_port_may_still_be_doing() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("هەوار", "IQD", json!({})).await;
    for (state, said, never) in [
        ("suspended", "until somebody makes the change", "still shut"),
        ("active", "still shut", "may still be open"),
        ("cancelled", "may still be open", "still shut"),
    ] {
        let set = isp
            .ok(
                "isp.customer.state",
                json!({"id": customer, "state": state, "reason": "asked"}),
            )
            .await;
        let note = set["note"].as_str().expect("a note");
        assert!(note.contains("nothing was sent to a device"), "{note}");
        assert!(
            note.contains(said) && !note.contains(never),
            "{state}: {note}"
        );
        assert_eq!(set["device_changed"], json!(false));
        assert!(
            set["customer"]["state_since"].is_i64(),
            "since when is asked for every month: {set:#}"
        );
    }
}

/// When an account came into its state is when it changed, not when somebody
/// last pressed the button.
#[tokio::test]
async fn an_account_is_suspended_since_the_day_it_was() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Since When", "IQD", json!({})).await;
    let suspend = json!({"id": customer, "state": "suspended"});
    let first = isp.ok("isp.customer.state", suspend.clone()).await["customer"]["state_since"]
        .as_i64()
        .expect("a moment");
    while nocturne_app::util::now_ms() == first {
        tokio::task::yield_now().await;
    }
    let again = isp.ok("isp.customer.state", suspend).await;
    assert_eq!(again["customer"]["state_since"], json!(first));
    // A save of the customer's address is not a change of it either.
    isp.ok(
        "isp.customer.save",
        json!({"id": customer, "address": "Erbil"}),
    )
    .await;
    let read = isp.ok("isp.customer.get", json!({"id": customer})).await;
    assert_eq!(read["customer"]["state_since"], json!(first));
}

/// An account that is closed while its plans run on has no last day, and a
/// billing run could then only guess. Closing it names one.
#[tokio::test]
async fn cancelling_an_account_ends_its_plans_on_the_day_they_left() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Moved Away", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = in_days(-60);
    let running = sold(&isp, &customer, &tariff, &first).await;
    let gone = sold(&isp, &customer, &tariff, &first).await;
    isp.ok(
        "isp.subscription.end",
        json!({"id": gone, "last_day": in_days(-30)}),
    )
    .await;
    let coming = sold(&isp, &customer, &tariff, &in_days(5)).await;
    // A plan with a first day in an earlier month is proposed bills from the
    // month it was entered in, which is this one. With a bill of its first
    // days it is proposed the rest, whatever day of a month this runs on.
    isp.ok(
        "isp.invoice.draft",
        json!({"customer_id": customer, "subscription_id": running,
               "first_day": first, "last_day": in_days(-51)}),
    )
    .await;

    // A day that has not come is the plan's last day and not the account's.
    let err = isp
        .err(
            "isp.customer.state",
            json!({"id": customer, "state": "cancelled", "last_day": in_days(3)}),
        )
        .await;
    assert_eq!(err.code, "invalid");
    let err = isp
        .err(
            "isp.customer.state",
            json!({"id": customer, "state": "suspended", "last_day": in_days(-3)}),
        )
        .await;
    assert_eq!(err.code, "invalid", "a suspended account's plans go on");
    assert_eq!(plans(&isp, &customer).await.len(), 3);

    let set = isp
        .ok(
            "isp.customer.state",
            json!({"id": customer, "state": "cancelled", "last_day": in_days(-5),
                   "reason": "moved away"}),
        )
        .await;
    let rows = list(
        &isp.ok("isp.subscriptions", json!({"customer_id": customer}))
            .await,
    );
    let last_day = |id: &str| {
        rows.iter()
            .find(|row| row["id"] == json!(id))
            .expect("the plan")["last_day"]
            .clone()
    };
    assert_eq!(
        (last_day(&running), last_day(&gone), last_day(&coming)),
        (
            json!(in_days(-5)),
            json!(in_days(-30)),
            // It never began, and never will.
            Value::Null
        )
    );
    assert!(rows.iter().all(|row| row["state"] == json!("ended")));
    // What the change did is in its answer: whose final bill is still due.
    let closed = list(&set["ended"]);
    assert_eq!(closed.len(), 2, "{set:#}");
    let final_bill = closed
        .iter()
        .find(|plan| plan["subscription_id"] == json!(running))
        .expect("the plan that ran");
    assert_eq!(
        final_bill["unbilled"],
        json!({"first_day": in_days(-50), "last_day": in_days(-5), "days": 46})
    );
    assert!(
        set["note"]
            .as_str()
            .is_some_and(|note| note.contains("2 plans ended"))
    );

    // A plan of theirs does not go on while they are gone.
    let undo = json!({"id": running, "undo": true});
    let err = isp.err("isp.subscription.end", undo.clone()).await;
    assert_eq!(err.code, "conflict");
    // Nor does it by itself when they are back, which the answer says: an
    // account that is active and billed nothing looks like any other.
    let reminded = |change: &Value| {
        change["note"]
            .as_str()
            .is_some_and(|note| note.contains("stay ended"))
    };
    let state = |state: &str| json!({"id": customer, "state": state});
    let back = isp.ok("isp.customer.state", state("active")).await;
    assert!(reminded(&back), "{back:#}");
    isp.ok("isp.subscription.end", undo).await;
    isp.ok("isp.customer.state", state("suspended")).await;
    let back = isp.ok("isp.customer.state", state("active")).await;
    assert!(!reminded(&back), "their plan runs: {back:#}");
}

/// The plan had been amended before anybody heard that the customer was gone:
/// its old terms had a last day by then, and it was later than the real one.
#[tokio::test]
async fn an_account_closed_from_before_an_amendment_ends_the_old_terms_too() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Long Gone", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 31_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-12-01").await;
    isp.ok(
        "isp.subscription.amend",
        json!({"id": plan, "mbit": 100, "first_day": "2025-12-11"}),
    )
    .await;
    // Another plan that somebody ended themselves keeps the day it was given.
    let other = sold(&isp, &customer, &tariff, "2025-12-01").await;
    isp.ok(
        "isp.subscription.end",
        json!({"id": other, "last_day": "2025-12-20"}),
    )
    .await;
    let closed = isp
        .ok(
            "isp.customer.state",
            json!({"id": customer, "state": "cancelled", "last_day": "2025-12-05"}),
        )
        .await;
    let ended_plans = list(&closed["ended"]);
    assert_eq!(ended_plans.len(), 1, "one plan, once: {closed:#}");
    assert_eq!(ended_plans[0]["last_day"], json!("2025-12-05"));
    let mut rows = plans(&isp, &customer).await;
    rows.sort();
    assert_eq!(
        rows,
        [
            ended("2025-12-01", Some("2025-12-05")),
            ended("2025-12-01", Some("2025-12-20")),
            ended("2025-12-11", None),
        ]
    );
    let bill = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(
        bill["invoice"]["total"]["minor"],
        json!(25_000),
        "five days of the one and twenty of the other: {bill:#}"
    );
}

/// The offset a plan was agreed under goes with it: a business that corrects
/// its calendar afterwards has not moved anybody's first day.
#[tokio::test]
async fn a_plan_keeps_its_days_when_the_business_changes_its_calendar() {
    let isp = Isp::start(false, &[]).await;
    let set = |minutes: i64| json!({"section": "isp", "value": {"utc_offset_minutes": minutes}});
    isp.ok("settings.set", set(180)).await;
    let customer = isp.customer("Same Days", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 31_000, "IQD", "monthly")
        .await;
    let plan = sold(&isp, &customer, &tariff, "2025-12-08").await;
    let started = isp
        .ok("isp.subscriptions", json!({"customer_id": customer}))
        .await[0]["started_at"]
        .clone();
    assert_eq!(started, json!(midnight("2025-12-08") - 3 * 3_600_000));
    // At this offset that moment is the evening of the 7th.
    isp.ok("settings.set", set(0)).await;
    assert_eq!(
        plans(&isp, &customer).await,
        [active("2025-12-08", None)],
        "the day it was sold from is the day"
    );
    isp.ok(
        "isp.subscription.end",
        json!({"id": plan, "last_day": "2025-12-10"}),
    )
    .await;
    let invoice = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(
        invoice["invoice"]["total"]["minor"],
        json!(3_000),
        "the 8th, the 9th and the 10th"
    );
    assert_eq!(
        invoice["invoice"]["lines"][0]["period_end"],
        json!(midnight("2025-12-11")),
        "written in the calendar of the bill"
    );
    assert_eq!(DAY_MS, 86_400_000);
}

/// A change that was taken back stays taken back once other terms have gone
/// on over its day: with both in force, every day from then on would be
/// charged twice.
#[tokio::test]
async fn a_change_that_was_taken_back_cannot_go_on_beside_the_terms_that_came_instead() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Twice Amended", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let first = sold(&isp, &customer, &tariff, &in_days(-40)).await;
    let amend = async |mbit: i64, from: String| {
        isp.ok(
            "isp.subscription.amend",
            json!({"id": first, "mbit": mbit, "first_day": from}),
        )
        .await["subscription"]
            .clone()
    };
    let dropped = amend(100, in_days(20)).await;
    isp.ok(
        "isp.subscription.end",
        json!({"id": dropped["id"], "ended_at": dropped["started_at"]}),
    )
    .await;
    isp.ok("isp.subscription.end", json!({"id": first, "undo": true}))
        .await;
    amend(20, in_days(0)).await;
    let err = isp
        .err(
            "isp.subscription.end",
            json!({"id": dropped["id"], "undo": true}),
        )
        .await;
    assert_eq!(err.code, "conflict", "{}", err.message);
    let going_on = isp
        .ok(
            "isp.subscriptions",
            json!({"customer_id": customer, "state": "active"}),
        )
        .await;
    assert_eq!(list(&going_on).len(), 1, "{going_on:#}");
}

/// Closed from the 5th, with new terms from the 11th, and a mistake: letting
/// the new terms go on leaves five days on no terms, which is said, and the
/// old ones can have them back without taking the place of the new.
#[tokio::test]
async fn days_between_two_sets_of_terms_are_named_when_a_closed_account_comes_back() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Closed By Mistake", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 31_000, "IQD", "monthly")
        .await;
    let first = sold(&isp, &customer, &tariff, "2025-12-01").await;
    let second = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": first, "mbit": 100, "first_day": "2025-12-11"}),
        )
        .await["subscription"]["id"]
        .clone();
    isp.ok(
        "isp.customer.state",
        json!({"id": customer, "state": "cancelled", "last_day": "2025-12-05"}),
    )
    .await;
    isp.ok(
        "isp.customer.state",
        json!({"id": customer, "state": "active"}),
    )
    .await;
    let back = isp
        .ok("isp.subscription.end", json!({"id": second, "undo": true}))
        .await;
    assert_eq!(
        back["between"],
        json!({"subscription_id": first, "tariff_name": "Home 50",
               "first_day": "2025-12-06", "last_day": "2025-12-10", "days": 5}),
        "{back:#}"
    );
    let filled = isp
        .ok("isp.subscription.end", json!({"id": first, "undo": true}))
        .await;
    assert_eq!(filled["between"], Value::Null);
    assert_eq!(filled["taken_back"], json!([]));
    let mut rows = plans(&isp, &customer).await;
    rows.sort();
    assert_eq!(
        rows,
        [
            active("2025-12-11", None),
            ended("2025-12-01", Some("2025-12-10")),
        ]
    );
    let bill = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(bill["invoice"]["total"]["minor"], json!(31_000), "{bill:#}");
    // Nothing lies between them now, and the new terms are the plan.
    let err = isp
        .err("isp.subscription.end", json!({"id": first, "undo": true}))
        .await;
    assert_eq!(err.code, "conflict", "{}", err.message);
}

/// Three sets of terms, of which the later two were taken back and the first
/// went on: the last of them is not let in beside it, although what it
/// amended is over.
#[tokio::test]
async fn terms_that_followed_a_change_taken_back_cannot_go_on_beside_the_first() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Twice Dropped", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 31_000, "IQD", "monthly")
        .await;
    let first = json!(sold(&isp, &customer, &tariff, &in_days(-40)).await);
    let amend = async |id: &Value, mbit: i64, from: String| {
        isp.ok(
            "isp.subscription.amend",
            json!({"id": id, "mbit": mbit, "first_day": from}),
        )
        .await["subscription"]["id"]
            .clone()
    };
    let second = amend(&first, 100, in_days(10)).await;
    let third = amend(&second, 200, in_days(20)).await;
    isp.ok("isp.subscription.end", json!({"id": first, "undo": true}))
        .await;
    let err = isp
        .err("isp.subscription.end", json!({"id": third, "undo": true}))
        .await;
    assert_eq!(err.code, "conflict", "{}", err.message);
}

/// Nobody who moved from a year to paying by the month is asked for the rest
/// of the year at once.
#[tokio::test]
async fn a_year_moved_to_monthly_terms_is_proposed_up_to_that_day_and_then_by_the_month() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("By The Month", "IQD", json!({})).await;
    let yearly = isp
        .tariff("Year", 50, "flat", 365_000, "IQD", "yearly")
        .await;
    let monthly = isp
        .tariff("Month", 50, "flat", 62_000, "IQD", "monthly")
        .await;
    let first = sold(&isp, &customer, &yearly, &in_days(0)).await;
    let second = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": first, "tariff_id": monthly, "first_day": in_days(100)}),
        )
        .await["subscription"]["id"]
        .clone();
    let next = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "subscription_id": second}),
        )
        .await;
    assert_eq!(
        next["invoice"]["total"]["minor"],
        // 365 days of a year of 365, or of one with a 29 February in it.
        json!(if in_days(365)[5..] == in_days(0)[5..] {
            100_000
        } else {
            99_727
        }),
        "a hundred days of the year, and no month after them: {next:#}"
    );
    let standing = isp.ok("isp.customer.get", json!({"id": customer})).await["billing"]["plans"][0]
        ["next"]
        .clone();
    assert_eq!(standing["first_day"], json!(in_days(100)), "{standing}");
    assert!(standing["days"].as_i64().expect("days") <= 31, "{standing}");
}
