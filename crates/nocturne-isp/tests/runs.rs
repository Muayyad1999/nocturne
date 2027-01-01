//! Billing everybody, and issuing what came of it: who is in the answer, who
//! is left out and by what name, and what a preview may and may not do.

mod common;

use chrono::NaiveDate;
use common::{Isp, list};
use nocturne_isp::model::{Customer, CustomerState};
use serde_json::{Value, json};

fn midnight(day: &str) -> i64 {
    day.parse::<NaiveDate>()
        .expect("a date")
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_utc()
        .timestamp_millis()
}

/// A customer on the 31,000 plan from a day: a thousand dinars a day in any
/// month of thirty-one.
async fn on_a_plan(isp: &Isp, tariff: &str, name: &str, first_day: &str) -> String {
    let customer = isp.customer(name, "IQD", json!({})).await;
    isp.ok(
        "isp.subscription.create",
        json!({"customer_id": customer, "tariff_id": tariff, "first_day": first_day}),
    )
    .await;
    customer
}

async fn thousand_a_day(isp: &Isp) -> String {
    isp.tariff("Home 50", 50, "flat", 31_000, "IQD", "monthly")
        .await
}

fn row<'a>(run: &'a Value, among: &str, customer: &str) -> &'a Value {
    run[among]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["customer_id"] == json!(customer))
        })
        .unwrap_or_else(|| panic!("{customer} is not in {among}: {run:#}"))
}

/// Everybody is accounted for, whatever the run was asked to do.
fn adds_up(run: &Value) {
    let named = list(&run["invoices"]).len() + list(&run["skipped"]).len();
    assert_eq!(
        run["considered"].as_u64(),
        Some(named as u64),
        "considered is not billed and left out together: {run:#}"
    );
}

/// The fault this came from: an account cancelled on the 20th and one
/// suspended on the 12th were in no list at all, the total fell from 300,000
/// to 267,156, and the note said that everybody left out was named.
#[tokio::test]
async fn a_run_accounts_for_everybody_who_had_a_plan_in_the_period() {
    let isp = Isp::start(false, &[]).await;
    let tariff = thousand_a_day(&isp).await;
    let stays = on_a_plan(&isp, &tariff, "Stays", "2025-01-01").await;
    let left = on_a_plan(&isp, &tariff, "نور", "2025-01-01").await;
    isp.ok(
        "isp.customer.state",
        json!({"id": left, "state": "cancelled", "last_day": "2025-12-20", "reason": "moved"}),
    )
    .await;
    let suspended = on_a_plan(&isp, &tariff, "Suspended", "2025-01-01").await;
    let since = isp
        .ok(
            "isp.customer.state",
            json!({"id": suspended, "state": "suspended", "reason": "two months unpaid"}),
        )
        .await["customer"]["state_since"]
        .clone();
    // An account with nothing sold to it is looked at because it is active.
    let nothing_sold = isp.customer("Nothing Sold", "IQD", json!({})).await;
    // These two had no plan on any day of December, and are nobody's worry.
    let long_gone = on_a_plan(&isp, &tariff, "Long Gone", "2025-01-01").await;
    isp.ok(
        "isp.customer.state",
        json!({"id": long_gone, "state": "cancelled", "last_day": "2025-11-30"}),
    )
    .await;
    let never_served = isp.customer("Never Served", "IQD", json!({})).await;
    isp.ok(
        "isp.customer.state",
        json!({"id": never_served, "state": "suspended"}),
    )
    .await;

    let december = json!({"month": "2025-12"});
    let preview = isp.ok("isp.invoice.run", december.clone()).await;
    adds_up(&preview);
    assert_eq!(preview["considered"], json!(4), "{preview:#}");
    assert_eq!(
        row(&preview, "invoices", &stays)["total"]["minor"],
        json!(31_000)
    );
    // Billed to the last day like anybody else, and it says so.
    let last = row(&preview, "invoices", &left);
    assert_eq!(
        (
            &last["customer_name"],
            &last["state"],
            &last["total"]["minor"],
            &last["charges"][0]["last_day"]
        ),
        (
            &json!("نور"),
            &json!("cancelled"),
            &json!(20_000),
            &json!("2025-12-20")
        )
    );
    // Left out, by name, with since when and what a tick would bill.
    let held = row(&preview, "skipped", &suspended);
    assert_eq!(
        (
            &held["customer_name"],
            &held["code"],
            &held["since"],
            &held["would_be"]["minor"]
        ),
        (
            &json!("Suspended"),
            &json!("suspended"),
            &since,
            &json!(31_000)
        )
    );
    assert!(
        held["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("suspended since")),
        "{held:#}"
    );
    assert_eq!(
        row(&preview, "skipped", &nothing_sold)["code"],
        json!("nothing")
    );
    assert_eq!(
        preview["totals"][0]["minor"],
        json!(51_000),
        "what is not billed is not in the total"
    );

    // Ticked, they are billed, and the rest is as it was.
    let mut ticked = december;
    ticked["suspended_ids"] = json!([suspended]);
    ticked["dry_run"] = json!(false);
    let run = isp.ok("isp.invoice.run", ticked).await;
    adds_up(&run);
    assert_eq!(run["drafted"], json!(3));
    assert_eq!(
        row(&run, "invoices", &suspended)["total"]["minor"],
        json!(31_000)
    );
    assert_eq!(run["totals"][0]["minor"], json!(82_000));
    // The next one finds them all billed, and still names them.
    let again = isp.ok("isp.invoice.run", json!({"month": "2025-12"})).await;
    adds_up(&again);
    assert_eq!(again["considered"], json!(4));
    assert_eq!(row(&again, "skipped", &left)["code"], json!("billed"));
    assert_eq!(
        row(&again, "skipped", &suspended)["code"],
        json!("billed"),
        "a suspended customer who is billed already is not offered a tick: {again:#}"
    );
}

/// Accounts that were cancelled before cancelling ended the plans: the run
/// does not guess when they left, and it does not forget them either.
#[tokio::test]
async fn a_cancelled_account_with_a_plan_that_has_no_last_day_is_named_and_not_billed() {
    let isp = Isp::start(false, &[]).await;
    let tariff = thousand_a_day(&isp).await;
    let customer = on_a_plan(&isp, &tariff, "Closed Long Ago", "2025-01-01").await;
    // No method leaves one like this any more, so it is put where the
    // version before this one would have.
    let store = isp.app.store();
    let account = nocturne_isp::db::require_customer(store, &customer).expect("the account");
    nocturne_isp::db::put_customer(
        store,
        &Customer {
            state: CustomerState::Cancelled,
            ..account
        },
    )
    .expect("closed as it used to be");

    let run = isp
        .ok(
            "isp.invoice.run",
            json!({"month": "2025-12", "dry_run": false}),
        )
        .await;
    adds_up(&run);
    let held = row(&run, "skipped", &customer);
    assert_eq!(held["code"], json!("open_plan"));
    assert!(
        held["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("Home 50 has no last day")),
        "{held:#}"
    );
    assert!(list(&isp.ok("isp.invoices", json!({})).await).is_empty());

    // Closing it once more, with the day they left, puts that right.
    isp.ok(
        "isp.customer.state",
        json!({"id": customer, "state": "cancelled", "last_day": "2025-12-04"}),
    )
    .await;
    let run = isp.ok("isp.invoice.run", json!({"month": "2025-12"})).await;
    assert_eq!(
        row(&run, "invoices", &customer)["total"]["minor"],
        json!(4_000)
    );
}

/// Somebody who joined on the 25th and was not billed for those days: the
/// run for the month after says that they are still open.
#[tokio::test]
async fn a_run_says_which_days_before_it_were_never_billed() {
    let isp = Isp::start(false, &[]).await;
    let tariff = thousand_a_day(&isp).await;
    let today = nocturne_isp::calendar::Calendar::stored(0).day(nocturne_app::util::now_ms());
    let this_month = nocturne_isp::calendar::month_of(today).expect("this month");
    let text = nocturne_isp::calendar::day_text;
    let next_month = text(this_month.end)[..7].to_string();
    let customer = on_a_plan(&isp, &tariff, "Joined Late", &text(this_month.last())).await;
    let run = isp
        .ok("isp.invoice.run", json!({"month": next_month}))
        .await;
    let earlier = &row(&run, "invoices", &customer)["earlier"];
    assert_eq!(
        (&earlier["first_day"], &earlier["days"]),
        (&json!(text(this_month.last())), &json!(1)),
        "{run:#}"
    );
    // Billed, it is said no more.
    isp.ok(
        "isp.invoice.draft",
        json!({"customer_id": customer, "first_day": earlier["first_day"],
               "last_day": earlier["last_day"]}),
    )
    .await;
    let run = isp
        .ok("isp.invoice.run", json!({"month": next_month}))
        .await;
    assert!(row(&run, "invoices", &customer)["earlier"].is_null());
}

/// A tick is for somebody. One that names nobody is a mistake in the request,
/// and one that no longer has anything to do with the period is said.
#[tokio::test]
async fn a_tick_that_is_nobodys_stops_the_run_and_one_that_is_too_late_is_said() {
    let isp = Isp::start(false, &[]).await;
    let tariff = thousand_a_day(&isp).await;
    on_a_plan(&isp, &tariff, "Stays", "2025-01-01").await;
    let unserved = isp.customer("Unserved", "IQD", json!({})).await;
    isp.ok(
        "isp.customer.state",
        json!({"id": unserved, "state": "suspended"}),
    )
    .await;
    let err = isp
        .err(
            "isp.invoice.run",
            json!({"month": "2025-12", "suspended_ids": ["nobody"], "dry_run": false}),
        )
        .await;
    assert_eq!(err.code, "not_found");
    assert!(list(&isp.ok("isp.invoices", json!({})).await).is_empty());
    let run = isp
        .ok(
            "isp.invoice.run",
            json!({"month": "2025-12", "suspended_ids": [unserved]}),
        )
        .await;
    assert!(
        run["warnings"][0]
            .as_str()
            .is_some_and(|warning| warning.contains("Unserved")),
        "{run:#}"
    );
}

// ----------------------------------------------------------- issuing drafts

/// Nine drafts a month, checked one by one and issued together: what the
/// preview says is what goes out, per currency, and one that cannot go out
/// does not hold up the rest.
#[tokio::test]
async fn drafts_are_issued_together_after_a_preview_that_names_each() {
    let isp = Isp::start(false, &[]).await;
    let dinars = thousand_a_day(&isp).await;
    let dollars = isp
        .tariff("Office", 10, "flat", 2_500, "USD", "monthly")
        .await;
    on_a_plan(&isp, &dinars, "One", "2025-01-01").await;
    on_a_plan(&isp, &dinars, "Two", "2025-01-01").await;
    let abroad = isp.customer("Three", "USD", json!({})).await;
    isp.ok(
        "isp.subscription.create",
        json!({"customer_id": abroad, "tariff_id": dollars, "first_day": "2025-01-01"}),
    )
    .await;
    let run = isp
        .ok(
            "isp.invoice.run",
            json!({"month": "2025-12", "dry_run": false}),
        )
        .await;
    let mut ids: Vec<Value> = list(&run["invoices"])
        .iter()
        .map(|row| row["invoice_id"].clone())
        .collect();
    // One with nothing on it, which is never issued.
    let empty = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": abroad, "allow_empty": true}),
        )
        .await["invoice"]["id"]
        .clone();
    ids.push(empty.clone());
    // A single charge, which is for no days at all.
    let charge = isp
        .ok(
            "isp.invoice.draft",
            json!({
                "customer_id": abroad,
                "charge": {"description": "Installation", "amount": {"currency": "USD", "minor": 5_000}},
            }),
        )
        .await["invoice"]["id"]
        .clone();
    ids.push(charge.clone());
    // Ticked twice is one draft.
    ids.push(ids[0].clone());

    let audited = isp.audit().len();
    let mut events = isp.app.subscribe();
    // Asked for without saying so, it is a preview.
    let preview = isp.ok("isp.invoice.issue", json!({"ids": ids})).await;
    assert_eq!(preview["dry_run"], json!(true));
    assert_eq!(
        (&preview["considered"], &preview["issued"]),
        (&json!(5), &json!(0))
    );
    assert_eq!(list(&preview["invoices"]).len(), 4);
    assert!(list(&preview["invoices"]).iter().all(|row| {
        let span = if row["invoice_id"] == charge {
            "charge"
        } else {
            "monthly"
        };
        row["number"].is_null()
            && row["due_at"].is_i64()
            && row["customer_name"].is_string()
            && row["span"] == json!(span)
    }));
    let totals = json!([
        {"currency": "IQD", "minor": 62_000, "digits": 0, "text": "62000"},
        {"currency": "USD", "minor": 7_500, "digits": 2, "text": "75.00"},
    ]);
    assert_eq!(preview["totals"], totals, "per currency, and never one sum");
    assert_eq!(preview["not_issued"][0]["invoice_id"], empty);
    assert_eq!(isp.audit().len(), audited, "a preview is not an act");
    assert!(events.try_recv().is_err(), "and nothing changed");

    let done = isp
        .ok("isp.invoice.issue", json!({"ids": ids, "dry_run": false}))
        .await;
    assert_eq!(done["issued"], json!(4));
    assert_eq!(
        done["totals"], totals,
        "what was previewed is what went out"
    );
    assert!(
        list(&done["invoices"])
            .iter()
            .all(|row| row["number"].is_string())
    );
    assert_eq!(
        list(&isp.ok("isp.invoices", json!({"state": "issued"})).await).len(),
        4
    );
    // One announcement for all of them, and a trail that says what was set
    // out to be done and what was, tied together.
    let mut announced = Vec::new();
    while let Ok(event) = events.try_recv() {
        if event.topic == "isp.invoices.changed" {
            announced.push(event.payload);
        }
    }
    assert_eq!(announced.len(), 1, "{announced:#?}");
    assert_eq!(announced[0]["change"], json!("issued"));
    assert_eq!(list(&announced[0]["ids"]).len(), 4);
    let entries = isp.audit_entries();
    let of = |action: &str| {
        entries
            .iter()
            .find(|entry| entry.source == action)
            .unwrap_or_else(|| panic!("{action} is not in the trail"))
    };
    let (start, end) = (of("isp.invoice.issue.start"), of("isp.invoice.issue"));
    let said = |entry: &nocturne_app::store::LogEntry| {
        entry.body.as_ref().expect("the detail")["run"].clone()
    };
    assert!(said(start).is_string());
    assert_eq!(said(start), said(end));
    assert!(
        end.message.contains("Issued 4 of 5 drafts")
            && end.message.contains("75.00 USD")
            && end.message.contains("IQD"),
        "{}",
        end.message
    );

    // Pressed again on a stale list, each is where it went.
    let stale = isp
        .ok("isp.invoice.issue", json!({"ids": ids, "dry_run": false}))
        .await;
    assert_eq!(stale["issued"], json!(0));
    assert!(
        stale["not_issued"][0]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("issued already, as ")),
        "{stale:#}"
    );
}

#[tokio::test]
async fn an_id_that_is_no_draft_issues_none_of_the_others() {
    let isp = Isp::start(false, &[]).await;
    let tariff = thousand_a_day(&isp).await;
    let customer = on_a_plan(&isp, &tariff, "One", "2025-01-01").await;
    let draft = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await["invoice"]["id"]
        .clone();
    let err = isp
        .err(
            "isp.invoice.issue",
            json!({"ids": [draft, "nobody"], "dry_run": false}),
        )
        .await;
    assert_eq!(err.code, "not_found");
    // One or several, and not a guess at which was meant.
    for neither in [json!({}), json!({"id": draft, "ids": [draft]})] {
        assert_eq!(isp.err("isp.invoice.issue", neither).await.code, "invalid");
    }
    let read = isp.ok("isp.invoice.get", json!({"id": draft})).await;
    assert_eq!(read["state"], json!("draft"));
    // One can be asked about before it is issued, too.
    let would = isp
        .ok("isp.invoice.issue", json!({"id": draft, "dry_run": true}))
        .await;
    assert_eq!(would["state"], json!("draft"));
    assert!(would["due_at"].is_i64() && would["number"].is_null());
    let read = isp.ok("isp.invoice.get", json!({"id": draft})).await;
    assert!(read["due_at"].is_null(), "nothing was written: {read:#}");
}

/// A shutdown between two drafts: the numbered ones are in the trail, and
/// the others are said to be drafts still.
#[tokio::test]
async fn issuing_that_stops_for_a_shutdown_says_how_far_it_came() {
    let isp = Isp::start(false, &[]).await;
    let tariff = thousand_a_day(&isp).await;
    on_a_plan(&isp, &tariff, "One", "2025-01-01").await;
    on_a_plan(&isp, &tariff, "Two", "2025-01-01").await;
    let run = isp
        .ok(
            "isp.invoice.run",
            json!({"month": "2025-12", "dry_run": false}),
        )
        .await;
    let ids: Vec<Value> = list(&run["invoices"])
        .iter()
        .map(|row| row["invoice_id"].clone())
        .collect();
    isp.app.shutdown_token().cancel();
    let done = isp
        .ok("isp.invoice.issue", json!({"ids": ids, "dry_run": false}))
        .await;
    assert_eq!(
        (&done["considered"], &done["not_reached"], &done["issued"]),
        (&json!(0), &json!(2), &json!(0))
    );
    assert!(
        done["warnings"][0]
            .as_str()
            .is_some_and(|warning| warning.contains("shut")),
        "{done:#}"
    );
    let (_, message) = isp
        .audit()
        .into_iter()
        .find(|(action, _)| action == "isp.invoice.issue")
        .expect("the closing entry");
    assert!(message.contains("stopped"), "{message}");
}

/// The two ends of a replacement name each other by number, which is what is
/// on the paper in somebody's hand.
#[tokio::test]
async fn an_invoice_and_its_replacement_know_each_other_by_number() {
    let isp = Isp::start(false, &[]).await;
    let tariff = thousand_a_day(&isp).await;
    let customer = on_a_plan(&isp, &tariff, "One", "2025-01-01").await;
    let first = isp
        .invoice(
            &customer,
            (midnight("2025-12-01"), midnight("2026-01-01")),
            None,
            None,
        )
        .await;
    let reissued = isp
        .ok(
            "isp.invoice.reissue",
            json!({"id": first["id"], "reason": "wrong name"}),
        )
        .await;
    let draft = isp
        .ok("isp.invoice.get", json!({"id": reissued["draft"]["id"]}))
        .await;
    assert_eq!(draft["replaces_invoice"]["number"], first["number"]);
    assert_eq!(draft["replaces_invoice"]["id"], first["id"]);
    let voided = isp.ok("isp.invoice.get", json!({"id": first["id"]})).await;
    assert_eq!(voided["replaced_by_invoice"]["id"], draft["id"]);
    assert!(
        voided["replaced_by_invoice"]["number"].is_null(),
        "it is a draft and has none yet"
    );
    assert_eq!(voided["replaced_by_invoice"]["state"], json!("draft"));
    // And the note on the draft says it the same way, with the reason.
    assert_eq!(
        draft["note"],
        json!(format!(
            "replaces {}: wrong name",
            first["number"].as_str().expect("a number")
        ))
    );
    let issued = isp
        .ok("isp.invoice.issue", json!({"id": draft["id"]}))
        .await;
    let voided = isp.ok("isp.invoice.get", json!({"id": first["id"]})).await;
    assert_eq!(voided["replaced_by_invoice"]["number"], issued["number"]);
}

/// A customer whose December is billed is not done with when a second plan of
/// theirs was written down in January, or when a third is sold by the quarter:
/// the run that leaves them out says so, and which days.
#[tokio::test]
async fn a_customer_whose_month_is_billed_is_told_of_the_plans_it_is_not_billed_for() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Three Plans", "IQD", json!({})).await;
    let monthly = isp
        .tariff("Internet", 50, "flat", 31_000, "IQD", "monthly")
        .await;
    let late = isp
        .tariff("Television", 5, "flat", 9_000, "IQD", "monthly")
        .await;
    let quarter = isp
        .tariff("Office line", 5, "flat", 90_000, "IQD", "quarterly")
        .await;
    let sell = |tariff: String, first_day: &str| json!({"customer_id": customer, "tariff_id": tariff, "first_day": first_day});
    isp.ok("isp.subscription.create", sell(monthly, "2025-12-01"))
        .await;
    let december = json!({"month": "2025-12", "dry_run": false});
    let run = isp.ok("isp.invoice.run", december.clone()).await;
    adds_up(&run);
    // Billed to the last day there is: nothing else to say about them.
    let again = isp.ok("isp.invoice.run", december.clone()).await;
    let left_out = row(&again, "skipped", &customer);
    assert_eq!(left_out["code"], json!("billed"));
    assert_eq!(left_out["unbilled"], json!([]));
    assert_eq!(left_out["skipped_subscriptions"], json!([]));

    let late = isp
        .ok("isp.subscription.create", sell(late, "2025-12-15"))
        .await["subscription"]["id"]
        .clone();
    isp.ok("isp.subscription.create", sell(quarter, "2025-11-20"))
        .await;
    let again = isp.ok("isp.invoice.run", december).await;
    let left_out = row(&again, "skipped", &customer);
    assert_eq!(left_out["code"], json!("billed"));
    assert_eq!(
        left_out["unbilled"],
        json!([{"subscription_id": late, "tariff_name": "Television",
                "first_day": "2025-12-15", "last_day": "2025-12-31"}])
    );
    let apart = &left_out["skipped_subscriptions"];
    assert_eq!(apart[0]["tariff_name"], json!("Office line"));
    assert_eq!(apart[0]["code"], json!("own_period"));
    assert_eq!(
        apart[0]["own_period"]["first_day"],
        json!("2025-11-20"),
        "{left_out:#}"
    );
    // The sentence says it too, for whoever reads nothing else.
    let reason = left_out["reason"].as_str().expect("a reason");
    assert!(
        reason.contains("Television, 2025-12-15 to 2025-12-31") && reason.contains("Office line"),
        "{reason}"
    );
}

/// A plan sold by the year that began and ended within the month is charged
/// by a bill for that month, so a month that was billed before the plan was
/// written down has to name it like one sold by the month.
#[tokio::test]
async fn a_year_that_lies_within_a_billed_month_is_named_by_its_days() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Ten Days of a Year", "IQD", json!({})).await;
    let monthly = isp
        .tariff("Internet", 50, "flat", 31_000, "IQD", "monthly")
        .await;
    let yearly = isp
        .tariff("Mast", 5, "flat", 365_000, "IQD", "yearly")
        .await;
    isp.ok(
        "isp.subscription.create",
        json!({"customer_id": customer, "tariff_id": monthly, "first_day": "2025-12-01"}),
    )
    .await;
    let december = json!({"month": "2025-12", "dry_run": false});
    isp.ok("isp.invoice.run", december.clone()).await;
    let mast = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": customer, "tariff_id": yearly, "first_day": "2025-12-10"}),
        )
        .await["subscription"]["id"]
        .clone();
    isp.ok(
        "isp.subscription.end",
        json!({"id": mast, "last_day": "2025-12-19"}),
    )
    .await;
    let run = isp.ok("isp.invoice.run", december).await;
    assert_eq!(
        row(&run, "skipped", &customer)["unbilled"],
        json!([{"subscription_id": mast, "tariff_name": "Mast",
                "first_day": "2025-12-10", "last_day": "2025-12-19"}])
    );
    // What is named can be drafted: ten days of the 365 the price is for.
    let bill = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "subscription_id": mast, "month": "2025-12"}),
        )
        .await;
    assert_eq!(bill["invoice"]["total"]["minor"], json!(10_000));
}
