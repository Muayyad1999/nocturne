//! What a bill charges for the time a plan was in force: whole days of the
//! business's calendar, and a figure anybody can work out again on paper.
//!
//! Every expected amount below is the sum a person does with the bill in
//! front of them — the price, times the days, over the days of the period —
//! written out as a number, so that a change of the arithmetic cannot agree
//! with itself.

mod common;

use chrono::{Months, NaiveDate};
use common::{DAY_MS, Isp, list};
use nocturne_isp::calendar::Calendar;
use nocturne_isp::model::Invoice;
use serde_json::{Value, json};

const HOUR_MS: i64 = 3_600_000;

/// The first moment of a day in UTC, which is the calendar of these tests
/// unless one says otherwise.
fn midnight(day: &str) -> i64 {
    at(day, 0)
}

/// The same in a calendar so many minutes ahead of UTC.
fn at(day: &str, offset_minutes: i64) -> i64 {
    day.parse::<NaiveDate>()
        .expect("a date")
        .and_hms_opt(0, 0, 0)
        .expect("midnight")
        .and_utc()
        .timestamp_millis()
        - offset_minutes * 60_000
}

/// What day it is where the business is, and the day after so many months.
fn today() -> NaiveDate {
    Calendar::stored(0)
        .date(nocturne_app::util::now_ms())
        .expect("today")
}

/// A customer on one plan from a moment.
async fn on_a_plan(isp: &Isp, currency: &str, minor: i64, period: &str, from: Value) -> String {
    let name = format!("Plan {}", nocturne_app::util::new_id());
    let customer = isp.customer(&name, currency, json!({})).await;
    let tariff = isp.tariff(&name, 50, "flat", minor, currency, period).await;
    let mut params = json!({"customer_id": customer, "tariff_id": tariff});
    for (key, value) in from.as_object().expect("when it begins") {
        params[key] = value.clone();
    }
    isp.ok("isp.subscription.create", params).await;
    customer
}

async fn bill(isp: &Isp, customer: &str, period: Value) -> Value {
    let mut params = period;
    params["customer_id"] = json!(customer);
    isp.ok("isp.invoice.draft", params).await["invoice"].clone()
}

fn days_of(line: &Value) -> (i64, i64) {
    (
        line["prorated"]["covered_days"].as_i64().unwrap_or(-1),
        line["prorated"]["period_days"].as_i64().unwrap_or(-1),
    )
}

/// The fault this decision came from: twenty-four of thirty-one days were
/// billed as 27,456 because the plan had been sold at twenty past nine in the
/// evening, and nobody could say where the 359 dinars came from.
#[tokio::test]
async fn a_part_of_a_month_is_charged_by_its_days_whatever_the_hour_the_plan_was_sold_at() {
    let isp = Isp::start(false, &[]).await;
    let december = json!({"month": "2025-12"});
    for hour in [0, 9 * HOUR_MS + 17 * 60_000, DAY_MS - 1] {
        let sold = json!({"started_at": midnight("2025-12-08") + hour});
        let customer = on_a_plan(&isp, "IQD", 35_000, "monthly", sold).await;
        let invoice = bill(&isp, &customer, december.clone()).await;
        let line = &invoice["lines"][0];
        assert_eq!(
            (&invoice["total"]["minor"], days_of(line)),
            (&json!(27_097), (24, 31)),
            "sold {hour} ms into the 8th: 35,000 times 24 over 31"
        );
        assert_eq!(line["prorated"]["whole_days"], json!(true));
        assert_eq!(line["prorated"]["exact"], json!(false));
        // The line says which days, and they are whole ones.
        assert_eq!(line["period_start"], json!(midnight("2025-12-08")));
        assert_eq!(line["period_end"], json!(midnight("2026-01-01")));
    }
    // And the day it ends on counts whole, whatever the hour somebody left at.
    for hour in [1, 14 * HOUR_MS, DAY_MS] {
        let sold = json!({"started_at": midnight("2025-01-01")});
        let customer = on_a_plan(&isp, "IQD", 35_000, "monthly", sold).await;
        let plan = isp
            .ok("isp.subscriptions", json!({"customer_id": customer}))
            .await[0]["id"]
            .clone();
        isp.ok(
            "isp.subscription.end",
            json!({"id": plan, "ended_at": midnight("2025-12-07") + hour}),
        )
        .await;
        let invoice = bill(&isp, &customer, december.clone()).await;
        assert_eq!(
            (&invoice["total"]["minor"], days_of(&invoice["lines"][0])),
            (&json!(7_903), (7, 31)),
            "ended {hour} ms into the 7th: 35,000 times 7 over 31"
        );
    }
}

#[tokio::test]
async fn the_price_times_the_days_over_the_days_of_the_month_is_the_amount() {
    let isp = Isp::start(false, &[]).await;
    for (currency, minor, first_day, month, amount) in [
        ("IQD", 25_000, "2025-12-08", "2025-12", 19_355),
        ("USD", 6_000, "2025-12-08", "2025-12", 4_645),
        // Seven days of a December, the first bill of somebody who joined on
        // the 25th.
        ("IQD", 35_000, "2025-12-25", "2025-12", 7_903),
        // The one day of a plan sold on the last of the month.
        ("IQD", 31_000, "2025-12-31", "2025-12", 1_000),
        // A February has its own length, and a leap one another.
        ("IQD", 28_000, "2025-02-15", "2025-02", 14_000),
        ("IQD", 29_000, "2028-02-15", "2028-02", 15_000),
        // The whole of it is the price and no sum at all.
        ("IQD", 35_000, "2025-12-01", "2025-12", 35_000),
    ] {
        let customer = on_a_plan(
            &isp,
            currency,
            minor,
            "monthly",
            json!({"first_day": first_day}),
        )
        .await;
        let invoice = bill(&isp, &customer, json!({"month": month})).await;
        assert_eq!(
            invoice["total"]["minor"],
            json!(amount),
            "{minor} {currency} from {first_day}"
        );
    }
}

/// East of UTC a day begins before midnight in UTC. The day counted is the
/// business's, or the first evening of every plan would be given away.
#[tokio::test]
async fn the_days_are_those_of_the_business_and_not_of_the_server() {
    let isp = Isp::start(false, &[]).await;
    isp.ok(
        "settings.set",
        json!({"section": "isp", "value": {"utc_offset_minutes": 180}}),
    )
    .await;
    // One in the morning of the 8th in Baghdad is still the 7th in UTC.
    let sold = json!({"started_at": at("2025-12-08", 180) + HOUR_MS});
    let customer = on_a_plan(&isp, "IQD", 35_000, "monthly", sold).await;
    let invoice = bill(&isp, &customer, json!({"month": "2025-12"})).await;
    assert_eq!(invoice["total"]["minor"], json!(27_097));
    assert_eq!(
        invoice["lines"][0]["period_start"],
        json!(at("2025-12-08", 180))
    );
    let row = &isp
        .ok("isp.subscriptions", json!({"customer_id": customer}))
        .await[0];
    assert_eq!(row["first_day"], json!("2025-12-08"));
    assert!(row["last_day"].is_null(), "no end was named: {row:#}");
}

/// A year sold over the counter this afternoon is a year, and its price is
/// what was agreed — not what is left of it by the hour.
#[tokio::test]
async fn a_year_sold_today_is_billed_at_its_price_and_for_a_year_from_today() {
    let isp = Isp::start(false, &[]).await;
    // No date at all: it begins now, at whatever hour the test runs.
    let customer = on_a_plan(&isp, "IQD", 380_000, "yearly", json!({})).await;
    let plan = isp.ok("isp.customer.get", json!({"id": customer})).await;
    let next = &plan["billing"]["plans"][0]["next"];
    let first = today();
    let last = first
        .checked_add_months(Months::new(12))
        .and_then(|day| day.pred_opt())
        .expect("a year from today");
    assert_eq!(
        (&next["first_day"], &next["last_day"], &next["whole"]),
        (
            &json!(first.to_string()),
            &json!(last.to_string()),
            &json!(true)
        ),
        "the screen is told which year it is: {plan:#}"
    );
    // The plan alone, with no period named, is billed for exactly that.
    let drafted = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer,
                   "subscription_id": plan["subscriptions"][0]["id"]}),
        )
        .await;
    let invoice = &drafted["invoice"];
    assert_eq!(invoice["total"]["minor"], json!(380_000));
    assert_eq!(invoice["span"], json!("yearly"));
    assert!(invoice["lines"][0]["prorated"].is_null(), "{invoice:#}");
    // And the year after it is next, not a second bill for this one.
    let after = isp.ok("isp.customer.get", json!({"id": customer})).await;
    assert_eq!(
        after["billing"]["plans"][0]["next"]["first_day"],
        json!(last.succ_opt().expect("the day after").to_string())
    );
    assert!(after["billing"]["unbilled"].is_null(), "{after:#}");
}

/// A yearly price is for a year. What a month of it costs is something
/// nobody agreed, so the month says no — and says which year would.
#[tokio::test]
async fn a_yearly_plan_is_billed_by_its_own_year_which_the_refusal_names() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        380_000,
        "yearly",
        json!({"first_day": "2025-09-10"}),
    )
    .await;
    let err = isp
        .err(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(err.code, "invalid");
    assert!(
        err.message.contains("agreed yearly") && err.message.contains("2025-09-10 to 2026-09-09"),
        "{}",
        err.message
    );
    let own = &err.details.expect("which year")["skipped"][0]["own_period"];
    let invoice = bill(
        &isp,
        &customer,
        json!({"first_day": own["first_day"], "last_day": own["last_day"]}),
    )
    .await;
    assert_eq!(invoice["total"]["minor"], json!(380_000));

    // Ended after 181 of its 365 days, it is charged those.
    let left = on_a_plan(
        &isp,
        "IQD",
        120_000,
        "yearly",
        json!({"first_day": "2025-09-01"}),
    )
    .await;
    let plan = isp
        .ok("isp.subscriptions", json!({"customer_id": left}))
        .await[0]["id"]
        .clone();
    isp.ok(
        "isp.subscription.end",
        json!({"id": plan, "last_day": "2026-02-28"}),
    )
    .await;
    let invoice = bill(
        &isp,
        &left,
        json!({"first_day": "2025-09-01", "last_day": "2026-02-28"}),
    )
    .await;
    assert_eq!(
        (&invoice["total"]["minor"], days_of(&invoice["lines"][0])),
        (&json!(59_507), (181, 365))
    );
}

/// "This month so far" and then the month's run: the two bills are the month
/// between them, and no day is on both.
#[tokio::test]
async fn a_bill_for_part_of_a_month_leaves_the_other_days_for_the_run() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        35_000,
        "monthly",
        json!({"first_day": "2025-01-01"}),
    )
    .await;
    let so_far = bill(
        &isp,
        &customer,
        json!({"first_day": "2025-12-01", "last_day": "2025-12-25"}),
    )
    .await;
    assert_eq!(
        (&so_far["total"]["minor"], &so_far["span"]),
        (&json!(28_226), &json!("days"))
    );
    let run = isp
        .ok(
            "isp.invoice.run",
            json!({"month": "2025-12", "dry_run": false}),
        )
        .await;
    let row = &run["invoices"][0];
    assert_eq!(row["total"]["minor"], json!(6_774), "{run:#}");
    let charge = &row["charges"][0];
    assert_eq!(
        (
            &charge["first_day"],
            &charge["last_day"],
            &charge["days"],
            &charge["period_days"]
        ),
        (
            &json!("2025-12-26"),
            &json!("2025-12-31"),
            &json!(6),
            &json!(31)
        )
    );
    assert_eq!(28_226 + 6_774, 35_000, "between them they are the month");
    assert!(
        row["warnings"]
            .as_array()
            .is_some_and(|warnings| warnings.iter().any(|warning| warning
                .as_str()
                .is_some_and(|text| text.contains("2025-12-01 to 2025-12-25")))),
        "the bill says why it is for six days: {row:#}"
    );
    // Now every day of it is on a bill, and says so.
    let err = isp
        .err(
            "isp.invoice.draft",
            json!({"customer_id": customer, "first_day": "2025-12-10", "last_day": "2025-12-28"}),
        )
        .await;
    assert_eq!(err.code, "conflict");
    assert!(err.message.contains("already has"), "{}", err.message);
}

/// On the day terms are amended the new ones count, and only they do.
#[tokio::test]
async fn the_day_of_an_amendment_is_charged_once_and_at_the_new_terms() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        31_000,
        "monthly",
        json!({"first_day": "2025-01-01"}),
    )
    .await;
    let plan = isp
        .ok("isp.subscriptions", json!({"customer_id": customer}))
        .await[0]["id"]
        .clone();
    // At half past two in the afternoon of the 11th.
    isp.ok(
        "isp.subscription.amend",
        json!({"id": plan, "price": {"currency": "IQD", "minor": 62_000},
               "from_at": midnight("2025-12-11") + 14 * HOUR_MS + 30 * 60_000}),
    )
    .await;
    let invoice = bill(&isp, &customer, json!({"month": "2025-12"})).await;
    let lines = list(&invoice["lines"]);
    assert_eq!(
        lines
            .iter()
            .map(|line| (line["amount"]["minor"].as_i64(), days_of(line)))
            .collect::<Vec<_>>(),
        [(Some(10_000), (10, 31)), (Some(42_000), (21, 31))],
        "ten days at 1,000 and twenty-one at 2,000"
    );
    // The rows a screen shows agree with the bill about whose the 11th is.
    let rows = list(
        &isp.ok("isp.subscriptions", json!({"customer_id": customer}))
            .await,
    );
    assert_eq!(
        (&rows[0]["first_day"], &rows[1]["last_day"]),
        (&json!("2025-12-11"), &json!("2025-12-10")),
        "{rows:#?}"
    );
}

/// A quarter of a plan that is sold by the month is three months of it, each
/// with its own days: a price a month is not a ninety-second of a quarter's.
#[tokio::test]
async fn a_monthly_plan_in_a_longer_period_is_charged_month_by_month() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        31_000,
        "monthly",
        json!({"first_day": "2025-10-17"}),
    )
    .await;
    let invoice = bill(
        &isp,
        &customer,
        json!({"first_day": "2025-10-01", "last_day": "2025-12-31"}),
    )
    .await;
    assert_eq!(invoice["span"], json!("quarterly"));
    assert_eq!(
        list(&invoice["lines"])
            .iter()
            .map(|line| line["amount"]["minor"].as_i64())
            .collect::<Vec<_>>(),
        [Some(15_000), Some(31_000), Some(31_000)],
        "fifteen of October's thirty-one days, and two whole months"
    );
    // The months are on that bill, so a run over one of them bills nobody.
    let run = isp.ok("isp.invoice.run", json!({"month": "2025-11"})).await;
    assert_eq!(run["drafted"], json!(0));
    assert_eq!(run["skipped"][0]["code"], json!("billed"));
    assert_eq!(
        run["skipped"][0]["invoice_id"], invoice["id"],
        "it says on which bill: {run:#}"
    );
}

/// What a preview says is what the draft is, and it writes nothing at all.
#[tokio::test]
async fn a_preview_of_one_invoice_writes_nothing_and_says_what_the_draft_would() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        35_000,
        "monthly",
        json!({"first_day": "2025-12-08"}),
    )
    .await;
    let audited = isp.audit().len();
    let mut events = isp.app.subscribe();
    let asked = json!({"customer_id": customer, "month": "2025-12", "dry_run": true});
    let preview = isp.ok("isp.invoice.draft", asked).await;
    assert_eq!(
        (
            &preview["dry_run"],
            &preview["invoice"]["total"]["minor"],
            &preview["invoice"]["id"]
        ),
        (&json!(true), &json!(27_097), &json!("")),
    );
    assert!(list(&isp.ok("isp.invoices", json!({})).await).is_empty());
    assert_eq!(isp.audit().len(), audited, "a preview is not an act");
    assert!(events.try_recv().is_err(), "and nothing changed");

    let drafted = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(drafted["dry_run"], json!(false));
    assert_eq!(
        drafted["invoice"]["total"], preview["invoice"]["total"],
        "the same function made both"
    );
}

/// An installation is for no month. The bill for it is dated today, may be
/// one of several in a day, and leaves every period to be billed.
#[tokio::test]
async fn a_single_charge_is_a_bill_for_no_period_and_blocks_none() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        31_000,
        "monthly",
        json!({"first_day": "2025-12-01"}),
    )
    .await;
    let installation = json!({
        "customer_id": customer,
        "charge": {"description": "Installation", "amount": {"currency": "IQD", "minor": 25_000}},
    });
    let first = isp.ok("isp.invoice.draft", installation.clone()).await;
    assert_eq!(first["invoice"]["span"], json!("charge"));
    assert_eq!(first["invoice"]["total"]["minor"], json!(25_000));
    assert_eq!(list(&first["invoice"]["lines"]).len(), 1);
    // A second router the same afternoon is a second bill, and not refused as
    // a period billed twice.
    isp.ok("isp.invoice.draft", installation).await;
    let month = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(month["invoice"]["total"]["minor"], json!(31_000));
    // An empty one, for lines somebody writes by hand.
    let empty = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "allow_empty": true}),
        )
        .await;
    assert_eq!(empty["invoice"]["span"], json!("charge"));
    assert!(list(&empty["invoice"]["lines"]).is_empty());
    // A charge for nothing is not one, and what a customer is owed is a
    // credit note.
    for minor in [0, -5_000] {
        let err = isp
            .err(
                "isp.invoice.draft",
                json!({"customer_id": customer,
                       "charge": {"description": "x",
                                  "amount": {"currency": "IQD", "minor": minor}}}),
            )
            .await;
        assert_eq!(err.code, "invalid", "{minor}");
    }
    // And saying nothing at all is still a question left open.
    let err = isp
        .err("isp.invoice.draft", json!({"customer_id": customer}))
        .await;
    assert!(err.message.contains("month"), "{}", err.message);
}

/// One plan of two, billed on its own: the other is left for whoever bills
/// the rest, and the plan billed alone is not billed again by them.
#[tokio::test]
async fn a_bill_for_one_plan_leaves_the_customers_other_plans_to_the_run() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        31_000,
        "monthly",
        json!({"first_day": "2025-01-01"}),
    )
    .await;
    let second = isp
        .tariff("Camera line", 10, "flat", 10_000, "IQD", "monthly")
        .await;
    let camera = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": customer, "tariff_id": second, "first_day": "2025-01-01"}),
        )
        .await["subscription"]["id"]
        .clone();
    let alone = bill(
        &isp,
        &customer,
        json!({"month": "2025-12", "subscription_id": camera}),
    )
    .await;
    assert_eq!(
        (&alone["total"]["minor"], &alone["for_subscription"]),
        (&json!(10_000), &camera)
    );
    let rest = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(rest["invoice"]["total"]["minor"], json!(31_000));
    assert_eq!(
        (&rest["skipped"][0]["code"], &rest["skipped"][0]["on"]["id"]),
        (&json!("billed"), &alone["id"]),
        "the draft says where the other plan is: {rest:#}"
    );
    // A plan that was entered after the month was billed can still be: the
    // refusal of the month names it.
    let late = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": customer, "tariff_id": second, "first_day": "2025-12-20"}),
        )
        .await["subscription"]["id"]
        .clone();
    let err = isp
        .err(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(err.code, "conflict");
    let unbilled = &err.details.expect("what is left")["unbilled"][0];
    assert_eq!(
        (&unbilled["subscription_id"], &unbilled["first_day"]),
        (&late, &json!("2025-12-20"))
    );
    let own = bill(
        &isp,
        &customer,
        json!({"month": "2025-12", "subscription_id": late}),
    )
    .await;
    assert_eq!(
        own["total"]["minor"],
        json!(3_871),
        "10,000 times 12 over 31"
    );
}

// ----------------------------------------------------------------- rounding

async fn round_dinars(isp: &Isp, step: i64) {
    isp.ok(
        "settings.set",
        json!({"section": "isp", "value": {"bill_rounding": {"IQD": step}}}),
    )
    .await;
}

/// There is no smaller note than 250 dinars, so a bill of 27,097 cannot be
/// paid. Rounding is off until somebody asks for it, and then it is a line
/// that says what it is.
#[tokio::test]
async fn a_rounded_bill_says_so_in_a_line_of_its_own() {
    let isp = Isp::start(false, &[]).await;
    let first = json!({"first_day": "2025-12-08"});
    let december = json!({"month": "2025-12"});
    let before = on_a_plan(&isp, "IQD", 35_000, "monthly", first.clone()).await;
    let unrounded = bill(&isp, &before, december.clone()).await;
    assert_eq!(unrounded["total"]["minor"], json!(27_097));

    round_dinars(&isp, 250).await;
    let customer = on_a_plan(&isp, "IQD", 35_000, "monthly", first.clone()).await;
    let rounded = bill(&isp, &customer, december.clone()).await;
    let lines = list(&rounded["lines"]);
    assert_eq!(
        (
            &rounded["total"]["minor"],
            &lines[0]["amount"]["minor"],
            &lines[1]["amount"]["minor"],
            &lines[1]["kind"],
        ),
        (
            &json!(27_000),
            &json!(27_097),
            &json!(-97),
            &json!("rounding")
        ),
        "the plan is still charged by its days: {rounded:#}"
    );
    // Only the currency it was set for.
    let dollars = on_a_plan(&isp, "USD", 6_000, "monthly", first).await;
    let bill_in_dollars = bill(&isp, &dollars, december).await;
    assert_eq!(bill_in_dollars["total"]["minor"], json!(4_645));

    // A line added to the draft rounds the new sum, with still one line of
    // rounding; one added to the older draft leaves it as it was written.
    let charge = |invoice: &Value| {
        json!({"invoice_id": invoice["id"], "description": "Cable",
               "amount": {"currency": "IQD", "minor": 10_100}})
    };
    let more = isp.ok("isp.invoice.line.add", charge(&rounded)).await;
    assert_eq!(
        more["total"]["minor"],
        json!(37_250),
        "37,197 to the nearest"
    );
    assert_eq!(
        list(&more["lines"])
            .iter()
            .filter(|line| line["kind"] == json!("rounding"))
            .count(),
        1
    );
    let older = isp.ok("isp.invoice.line.add", charge(&unrounded)).await;
    assert_eq!(older["total"]["minor"], json!(37_197));

    // Somebody takes the rounding off this one bill, and it stays off.
    let rounding = list(&more["lines"])
        .into_iter()
        .find(|line| line["kind"] == json!("rounding"))
        .expect("the rounding line");
    let exact = isp
        .ok(
            "isp.invoice.line.remove",
            json!({"invoice_id": more["id"], "line_id": rounding["id"]}),
        )
        .await;
    assert_eq!(exact["total"]["minor"], json!(37_197));
    let again = isp.ok("isp.invoice.line.add", charge(&more)).await;
    assert_eq!(again["total"]["minor"], json!(47_297));

    // Issued, it is what it says, and switching rounding off moves nothing.
    let issued = isp
        .ok("isp.invoice.issue", json!({"id": again["id"]}))
        .await;
    round_dinars(&isp, 0).await;
    let read = isp.ok("isp.invoice.get", json!({"id": issued["id"]})).await;
    assert_eq!(read["total"]["minor"], json!(47_297));
}

/// The place where somebody sees that no notes pay 27,097 is the draft, and
/// that draft was written before anybody had decided to round. It is rounded
/// where it is asked for, and no other one is.
#[tokio::test]
async fn a_draft_that_exists_is_rounded_when_somebody_asks_for_it() {
    let isp = Isp::start(false, &[]).await;
    let first = json!({"first_day": "2025-12-08"});
    let december = json!({"month": "2025-12"});
    let one = on_a_plan(&isp, "IQD", 35_000, "monthly", first.clone()).await;
    let other = on_a_plan(&isp, "IQD", 35_000, "monthly", first).await;
    let draft = bill(&isp, &one, december.clone()).await;
    let beside = bill(&isp, &other, december).await;
    let round = |to: i64| json!({"invoice_id": draft["id"], "round_to": to});

    let rounded = isp.ok("isp.invoice.line.add", round(250)).await;
    let lines = list(&rounded["lines"]);
    assert_eq!(
        (
            &rounded["total"]["minor"],
            &lines[1]["kind"],
            &lines[1]["amount"]["minor"]
        ),
        (&json!(27_000), &json!("rounding"), &json!(-97)),
        "{rounded:#}"
    );
    // Asked again, for other notes: one line of rounding, not two.
    let again = isp.ok("isp.invoice.line.add", round(1_000)).await;
    assert_eq!(list(&again["lines"]).len(), 2, "{again:#}");
    assert_eq!(again["total"]["minor"], json!(27_000));
    // The other draft is what it was, and so is the setting.
    let read = isp.ok("isp.invoice.get", json!({"id": beside["id"]})).await;
    assert_eq!(read["total"]["minor"], json!(27_097));
    let settings = isp.ok("settings.get", json!({"section": "isp"})).await;
    assert_eq!(settings["bill_rounding"], json!({}));

    // What is no rounding, or two things at once, or on an issued bill, is
    // refused, and the draft is what it was.
    for (params, why) in [
        (round(0), "to nothing"),
        (round(-250), "below nothing"),
        (round(250_000), "a nought too many"),
        (
            json!({"invoice_id": draft["id"], "round_to": 250, "description": "Cable",
                   "amount": {"currency": "IQD", "minor": 10_000}}),
            "a charge and the rounding at once",
        ),
        (
            json!({"invoice_id": draft["id"], "description": "Cable"}),
            "no amount",
        ),
    ] {
        let err = isp.err("isp.invoice.line.add", params).await;
        assert_eq!(err.code, "invalid", "{why}: {}", err.message);
    }
    let read = isp.ok("isp.invoice.get", json!({"id": draft["id"]})).await;
    assert_eq!(read["total"]["minor"], json!(27_000));
    isp.ok("isp.invoice.issue", json!({"id": draft["id"]}))
        .await;
    let err = isp.err("isp.invoice.line.add", round(250)).await;
    assert_eq!(err.code, "conflict", "{}", err.message);
}

#[tokio::test]
async fn a_rounding_that_is_no_rounding_is_refused_where_it_is_set() {
    let isp = Isp::start(false, &[]).await;
    for (value, why) in [
        (json!({"IQD": 250_000}), "a nought too many"),
        (json!({"IQD": 2.5}), "half a dinar"),
        (json!({"IQD": null}), "nothing at all"),
        (json!({"DINAR": 250}), "no such currency"),
    ] {
        let err = isp
            .err(
                "settings.set",
                json!({"section": "isp", "value": {"bill_rounding": value}}),
            )
            .await;
        assert_eq!(err.code, "invalid", "{why}");
    }
    // None of them was stored, so bills go on being made.
    let customer = on_a_plan(
        &isp,
        "IQD",
        35_000,
        "monthly",
        json!({"first_day": "2025-12-08"}),
    )
    .await;
    let invoice = bill(&isp, &customer, json!({"month": "2025-12"})).await;
    assert_eq!(invoice["total"]["minor"], json!(27_097));
}

/// A bill that replaces another is the same bill again, to be corrected: for
/// the one plan the first was for, rounded as the first was. One that forgot
/// either would leave the month's other plan looking billed, or ask for a sum
/// there are no notes for as soon as a line of it is put right.
#[tokio::test]
async fn a_bill_made_again_is_for_the_same_plan_and_rounded_the_same_way() {
    let isp = Isp::start(false, &[]).await;
    round_dinars(&isp, 250).await;
    let first = json!({"first_day": "2025-12-08"});
    let customer = on_a_plan(&isp, "IQD", 35_000, "monthly", first).await;
    let other = isp
        .tariff("Camera line", 10, "flat", 10_000, "IQD", "monthly")
        .await;
    isp.ok(
        "isp.subscription.create",
        json!({"customer_id": customer, "tariff_id": other, "first_day": "2025-01-01"}),
    )
    .await;
    let plans = isp
        .ok("isp.subscriptions", json!({"customer_id": customer}))
        .await;
    let plan = list(&plans)
        .into_iter()
        .find(|row| row["price"]["minor"] == json!(35_000))
        .expect("the plan")["id"]
        .clone();
    let alone = bill(
        &isp,
        &customer,
        json!({"month": "2025-12", "subscription_id": plan}),
    )
    .await;
    isp.ok("isp.invoice.issue", json!({"id": alone["id"]}))
        .await;
    // Nobody rounds any more by the time it is made again.
    round_dinars(&isp, 0).await;
    let again = isp
        .ok(
            "isp.invoice.reissue",
            json!({"id": alone["id"], "reason": "the cable was left out"}),
        )
        .await["draft"]
        .clone();
    assert_eq!(
        (
            &again["for_subscription"],
            &again["span"],
            &again["total"]["minor"]
        ),
        (&plan, &json!("monthly"), &json!(27_000)),
        "{again:#}"
    );
    let corrected = isp
        .ok(
            "isp.invoice.line.add",
            json!({"invoice_id": again["id"], "description": "Cable",
                   "amount": {"currency": "IQD", "minor": 10_100}}),
        )
        .await;
    assert_eq!(corrected["total"]["minor"], json!(37_250));
    // And the month's other plan is still to be billed.
    let run = isp.ok("isp.invoice.run", json!({"month": "2025-12"})).await;
    assert_eq!(
        run["invoices"][0]["total"]["minor"],
        json!(10_000),
        "{run:#}"
    );
}

// ------------------------------------------------------------ what exists

/// Bills written before plans were counted in whole days stay as they are,
/// the drafts too, and none of their days is billed a second time.
#[tokio::test]
async fn a_bill_from_before_whole_days_keeps_its_figure_and_its_days() {
    let isp = Isp::start(false, &[]).await;
    let sold_at = midnight("2025-12-08") - 9 * HOUR_MS;
    let customer = on_a_plan(
        &isp,
        "IQD",
        35_000,
        "monthly",
        json!({"started_at": sold_at}),
    )
    .await;
    let plan = isp
        .ok("isp.subscriptions", json!({"customer_id": customer}))
        .await[0]["id"]
        .clone();
    // As the version before this one wrote it: by the milliseconds, and with
    // none of the fields that came since. There is no method that makes one
    // any more, so it is put where that version would have left it.
    let old: Invoice = serde_json::from_value(json!({
        "id": "an-old-draft",
        "customer_id": customer,
        "customer_name": "An old draft",
        "currency": "IQD",
        "state": "draft",
        "period_start": midnight("2025-12-01"),
        "period_end": midnight("2026-01-01"),
        "utc_offset_minutes": 0,
        "lines": [{
            "id": "its-line",
            "kind": "subscription",
            "description": "Plan — 50 Mbit/s (part period)",
            "subscription_id": plan,
            "tariff_name": "Plan",
            "mbit": 50,
            "unit": "flat",
            "unit_price": {"currency": "IQD", "minor": 35_000},
            "full_period_price": {"currency": "IQD", "minor": 35_000},
            "period_start": sold_at,
            "period_end": midnight("2026-01-01"),
            "prorated": {
                "covered_ms": midnight("2026-01-01") - sold_at,
                "period_ms": 31 * DAY_MS,
                "covered_days": 24,
                "period_days": 31,
                "exact": false,
                "basis": "24 of the period's 31 days",
            },
            "amount": {"currency": "IQD", "minor": 27_520},
        }],
        "total": {"currency": "IQD", "minor": 27_520},
        "created_at": midnight("2026-01-02"),
        "updated_at": midnight("2026-01-02"),
    }))
    .expect("an invoice as it was stored");
    nocturne_isp::db::put_invoice(isp.app.store(), &old).expect("the old draft");
    round_dinars(&isp, 250).await;

    let read = isp
        .ok("isp.invoice.get", json!({"id": "an-old-draft"}))
        .await;
    assert_eq!(read["total"]["minor"], json!(27_520));
    assert_eq!(
        read["lines"][0]["prorated"]["whole_days"],
        json!(false),
        "a screen can tell that the days are not the whole sum"
    );
    // A line added to it changes the total by that line and by nothing else.
    let more = isp
        .ok(
            "isp.invoice.line.add",
            json!({"invoice_id": "an-old-draft", "description": "Cable",
                   "amount": {"currency": "IQD", "minor": 1_000}}),
        )
        .await;
    assert_eq!(more["total"]["minor"], json!(28_520));
    // Its days are taken: December is billed, and the 7th, whose evening it
    // charged, is not left over for another bill.
    let err = isp
        .err(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12"}),
        )
        .await;
    assert_eq!(err.code, "conflict");
    let err = isp
        .err(
            "isp.invoice.draft",
            json!({"customer_id": customer, "first_day": "2025-12-07",
                   "last_day": "2025-12-07"}),
        )
        .await;
    assert_eq!(err.code, "conflict", "{}", err.message);
    // The newest entry in these books is a year old, so the date is asked about.
    let asked = isp
        .err("isp.invoice.issue", json!({"id": "an-old-draft"}))
        .await;
    assert_eq!(asked.details.expect("why")["reason"], json!("clock"));
    let issued = isp
        .ok(
            "isp.invoice.issue",
            json!({"id": "an-old-draft", "date_confirmed": true}),
        )
        .await;
    assert_eq!(issued["total"]["minor"], json!(28_520));
}

/// A bill for a stretch that is no stretch, or for a slip in the year.
#[tokio::test]
async fn a_period_that_cannot_be_one_is_refused_in_words() {
    let isp = Isp::start(false, &[]).await;
    let customer = on_a_plan(
        &isp,
        "IQD",
        35_000,
        "monthly",
        json!({"first_day": "2025-01-01"}),
    )
    .await;
    for (first, last, said) in [
        ("2025-12-31", "2025-12-01", "ends after it starts"),
        ("2025-12-01", "3025-12-31", "ten years"),
        ("2025-13-01", "2025-12-31", "is not a date"),
        ("1/12/2025", "2025-12-31", "is not a date"),
    ] {
        let err = isp
            .err(
                "isp.invoice.draft",
                json!({"customer_id": customer, "first_day": first, "last_day": last}),
            )
            .await;
        assert_eq!(err.code, "invalid", "{first} to {last}");
        assert!(err.message.contains(said), "{first}: {}", err.message);
    }
    // A word it does not know is not read as a period left out.
    let err = isp
        .err(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-12", "last_dya": "2025-12-20"}),
        )
        .await;
    assert_eq!(err.code, "invalid");
    assert!(list(&isp.ok("isp.invoices", json!({})).await).is_empty());
}
