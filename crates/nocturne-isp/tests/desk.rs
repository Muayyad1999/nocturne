//! The rest of a day at the counter: deposits, what is charged once, the list
//! of who owes, and a computer whose clock is wrong.

mod common;

use common::{DAY_MS, Isp, START_OF_2025, assert_money_is_integer, drained, list};
use serde_json::{Value, json};

fn now() -> i64 {
    nocturne_app::util::now_ms()
}

fn iqd(minor: i64) -> Value {
    json!({"currency": "IQD", "minor": minor, "digits": 0, "text": minor.to_string()})
}

fn usd(minor: i64) -> Value {
    let text = format!("{}.{:02}", minor / 100, minor % 100);
    json!({"currency": "USD", "minor": minor, "digits": 2, "text": text})
}

/// A day of a UTC calendar, so many days from today.
fn day(from_today: i64) -> String {
    let at = now() + from_today * DAY_MS;
    chrono::DateTime::from_timestamp_millis(at)
        .expect("a moment")
        .format("%Y-%m-%d")
        .to_string()
}

async fn bill(isp: &Isp, customer: &str, amount: Value, due_days_ago: i64) -> String {
    let draft = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer,
                   "charge": {"description": "Service", "amount": amount}}),
        )
        .await;
    let id = draft["invoice"]["id"].as_str().expect("an id").to_string();
    let due = now() - due_days_ago * DAY_MS;
    isp.ok(
        "isp.invoice.issue",
        json!({"id": id, "issued_at": due.min(now()) - 2 * DAY_MS, "due_at": due}),
    )
    .await;
    id
}

// ------------------------------------------------------------------- deposits

/// Neither in what came in, nor in what anybody owes.
#[tokio::test]
async fn a_deposit_is_in_no_balance_and_no_revenue_until_it_is_kept() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let invoice = bill(&isp, &kawa, iqd(35_000), 10).await;
    let lately = json!({"since": now() - 40 * DAY_MS});
    let before = (
        isp.ok("isp.customer.get", json!({"id": kawa})).await["balance"].clone(),
        isp.ok("isp.summary", json!({})).await["outstanding"].clone(),
        isp.ok(
            "isp.revenue",
            json!({"since": now() - 40 * DAY_MS, "until": now() + DAY_MS}),
        )
        .await["received"]
            .clone(),
        isp.ok("isp.payments.totals", lately.clone()).await["received"].clone(),
    );
    let taken = isp
        .ok(
            "isp.deposit.take",
            json!({"customer_id": kawa, "amount": iqd(50_000), "held_for": "router",
                   "method": "cash", "taken_by": "Sara", "at": now() - 5 * DAY_MS}),
        )
        .await;
    assert_money_is_integer(&taken, "isp.deposit.take");
    assert_eq!(taken["state"], json!("held"));
    let number = taken["number"].as_str().expect("a number").to_string();
    assert!(number.starts_with("D-"), "{number}");
    let after = (
        isp.ok("isp.customer.get", json!({"id": kawa})).await["balance"].clone(),
        isp.ok("isp.summary", json!({})).await["outstanding"].clone(),
        isp.ok(
            "isp.revenue",
            json!({"since": now() - 40 * DAY_MS, "until": now() + DAY_MS}),
        )
        .await["received"]
            .clone(),
        isp.ok("isp.payments.totals", lately.clone()).await["received"].clone(),
    );
    assert_eq!(after, before);
    assert!(list(&isp.ok("isp.payments", json!({})).await).is_empty());
    // But it is in the drawer, and everybody who looks is told.
    let cash = isp.ok("isp.payments.totals", lately.clone()).await;
    assert_eq!(cash["deposits_taken"], json!([iqd(50_000)]));
    assert_eq!(cash["deposits_held"], json!([iqd(50_000)]));
    let detail = isp.ok("isp.customer.get", json!({"id": kawa})).await;
    assert_eq!(detail["deposits"][0]["number"], json!(number));
    let arrears = isp.ok("isp.arrears", json!({})).await;
    assert_eq!(arrears["customers"][0]["deposits"], json!([iqd(50_000)]));
    assert_eq!(arrears["customers"][0]["on_account"], json!([]));
    assert_eq!(arrears["customers"][0]["outstanding"], iqd(35_000));
    // It cannot be used for a bill, and the customer cannot be deleted.
    assert!(
        isp.err("isp.payment.settle", json!({"customer_id": kawa}))
            .await
            .message
            .contains("no money on account")
    );
    let holder = isp.customer("Only A Deposit", "USD", json!({})).await;
    isp.ok(
        "isp.deposit.take",
        json!({"customer_id": holder, "amount": iqd(25_000), "method": "cash"}),
    )
    .await;
    let err = isp.err("isp.customer.delete", json!({"id": holder})).await;
    assert!(err.message.contains("1 deposit"), "{}", err.message);

    // The router never came back. From today it is ours, and it was not
    // before.
    let err = isp
        .err("isp.deposit.keep", json!({"id": taken["id"]}))
        .await;
    assert!(err.message.contains("needs a reason"), "{}", err.message);
    let kept = isp
        .ok(
            "isp.deposit.keep",
            json!({"id": taken["id"], "reason": "lost the router"}),
        )
        .await;
    assert_eq!(kept["deposit"]["state"], json!("kept"));
    assert_eq!(kept["payment"]["number"], json!(number));
    assert_eq!(kept["payment"]["on_account"], iqd(50_000));
    let today = json!({"since": now() - DAY_MS});
    let cash = isp.ok("isp.payments.totals", today.clone()).await;
    assert_eq!(cash["kept_deposits"], json!([iqd(50_000)]));
    assert_eq!(cash["received"], json!([]), "nothing was handed over today");
    let revenue = isp
        .ok(
            "isp.revenue",
            json!({"since": now() - DAY_MS, "until": now() + DAY_MS}),
        )
        .await;
    assert_eq!(revenue["received"], json!([iqd(50_000)]));
    isp.ok("isp.payment.settle", json!({"customer_id": kawa}))
        .await;
    assert_eq!(
        isp.ok("isp.invoice.get", json!({"id": invoice})).await["outstanding"],
        iqd(0)
    );

    // It was under the bed after all.
    let held = isp
        .ok(
            "isp.deposit.reopen",
            json!({"id": taken["id"], "reason": "they found it"}),
        )
        .await;
    assert_eq!(held["deposit"]["state"], json!("held"));
    assert_eq!(held["voided"]["state"], json!("void"));
    assert_eq!(held["deposit"]["undone"][0]["state"], json!("kept"));
    assert_eq!(
        isp.ok("isp.invoice.get", json!({"id": invoice})).await["outstanding"],
        iqd(35_000),
        "what it had paid is owed again"
    );
}

#[tokio::test]
async fn a_deposit_is_given_back_once_with_who_and_when() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let taken = isp
        .ok(
            "isp.deposit.take",
            json!({"customer_id": kawa, "amount": iqd(50_000), "method": "cash",
                   "at": now() - 20 * DAY_MS}),
        )
        .await;
    let id = taken["id"].clone();
    let err = isp
        .err(
            "isp.deposit.give_back",
            json!({"id": id, "at": now() - 25 * DAY_MS}),
        )
        .await;
    assert!(err.message.contains("is before that"), "{}", err.message);
    let mut events = isp.app.subscribe();
    let back = isp
        .ok(
            "isp.deposit.give_back",
            json!({"id": id, "by": "Azad", "note": "router is fine", "at": now() - 2 * DAY_MS}),
        )
        .await;
    assert_eq!(back["state"], json!("given_back"));
    assert_eq!(back["ended_by"], json!("Azad"));
    let (topic, payload) = drained(&mut events).remove(0);
    assert_eq!(topic, "isp.deposits.changed");
    assert_eq!(payload["change"], json!("given_back"));
    assert_eq!(payload["customer_ids"], json!([kawa]));
    // Out of the drawer that day, and out of nothing that was received.
    let cash = isp
        .ok("isp.payments.totals", json!({"since": now() - 5 * DAY_MS}))
        .await;
    assert_eq!(cash["deposits_given_back"], json!([iqd(50_000)]));
    assert_eq!(cash["deposits_held"], json!([]));
    assert_eq!(cash["deposits_taken"], json!([]));
    assert_eq!(cash["received"], json!([]));
    for (method, params) in [
        ("isp.deposit.give_back", json!({"id": id})),
        ("isp.deposit.keep", json!({"id": id, "reason": "x"})),
        ("isp.deposit.void", json!({"id": id, "reason": "x"})),
    ] {
        let err = isp.err(method, params).await;
        assert_eq!(err.code, "conflict", "{method}");
        assert!(err.message.contains("was given back on"), "{}", err.message);
    }
    assert_eq!(
        list(&isp.ok("isp.deposits", json!({"state": "held"})).await).len(),
        0
    );
    isp.ok(
        "isp.deposit.reopen",
        json!({"id": id, "reason": "another customer's"}),
    )
    .await;
    assert_eq!(
        list(&isp.ok("isp.deposits", json!({"state": "held"})).await).len(),
        1
    );
    isp.ok(
        "isp.deposit.void",
        json!({"id": id, "reason": "never was one"}),
    )
    .await;
    let cash = isp
        .ok("isp.payments.totals", json!({"since": now() - 30 * DAY_MS}))
        .await;
    assert_eq!(cash["deposits_taken"], json!([]));
}

/// The payment a kept deposit became is a payment, and somebody can void it
/// where they see it. The money is still in the drawer then, and not ours.
#[tokio::test]
async fn voiding_the_payment_of_a_kept_deposit_holds_the_deposit_again() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let id = isp
        .ok(
            "isp.deposit.take",
            json!({"customer_id": kawa, "amount": usd(3_000), "method": "cash"}),
        )
        .await["id"]
        .clone();
    let kept = isp
        .ok(
            "isp.deposit.keep",
            json!({"id": id, "reason": "moved away"}),
        )
        .await;
    let mut events = isp.app.subscribe();
    isp.ok(
        "isp.payment.void",
        json!({"id": kept["payment"]["id"], "reason": "they came back"}),
    )
    .await;
    assert!(
        drained(&mut events)
            .iter()
            .any(|(topic, _)| topic == "isp.deposits.changed")
    );
    let held = list(&isp.ok("isp.deposits", json!({"state": "held"})).await);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0]["undone"][0]["reason"], json!("they came back"));
    assert!(held[0]["payment_id"].is_null());
}

// ------------------------------------------------------------- charged once

#[tokio::test]
async fn a_single_charge_has_its_price_in_the_list_and_goes_on_the_next_bill() {
    let isp = Isp::start(false, &[]).await;
    let price = isp
        .ok(
            "isp.charge.save",
            json!({"name": "Installation", "price": iqd(25_000)}),
        )
        .await;
    assert_eq!(price["created"], json!(true));
    for (params, code) in [
        (json!({"name": "installation", "price": iqd(1)}), "conflict"),
        (json!({"name": "Visit"}), "invalid"),
        (json!({"name": "Visit", "price": iqd(0)}), "invalid"),
        (json!({"name": " ", "price": iqd(5)}), "invalid"),
    ] {
        assert_eq!(isp.err("isp.charge.save", params).await.code, code);
    }
    isp.ok(
        "isp.charge.save",
        json!({"id": price["charge"]["id"], "price": iqd(30_000)}),
    )
    .await;
    // In dollars it is another price, for the customers who are billed in them.
    let dollars = isp
        .ok(
            "isp.charge.save",
            json!({"name": "Installation", "price": usd(3_500)}),
        )
        .await;
    assert_eq!(list(&isp.ok("isp.charges", json!({})).await).len(), 2);
    isp.ok("isp.charge.delete", json!({"id": dollars["charge"]["id"]}))
        .await;
    assert_eq!(
        isp.ok("isp.charges", json!({})).await[0]["price"],
        iqd(30_000)
    );

    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let plan = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let sold = |charge: Value| {
        json!({"customer_id": kawa, "tariff_id": plan, "first_day": "2025-10-10",
               "charges": [{"description": "Installation", "amount": charge}]})
    };
    // In another currency the whole sale is refused, and nothing of it is left.
    let err = isp.err("isp.subscription.create", sold(usd(2_000))).await;
    assert!(err.message.contains("is billed in IQD"), "{}", err.message);
    assert!(list(&isp.ok("isp.subscriptions", json!({})).await).is_empty());
    let sale = isp.ok("isp.subscription.create", sold(iqd(30_000))).await;
    assert_eq!(list(&sale["charges"]).len(), 1);
    let waiting = |detail: &Value| list(&detail["next_bill"]).len();
    let detail = isp.ok("isp.customer.get", json!({"id": kawa})).await;
    assert_eq!(waiting(&detail), 1);
    // The price list moves and what was agreed does not.
    isp.ok("isp.charge.delete", json!({"id": price["charge"]["id"]}))
        .await;

    // A preview holds it and takes nothing away.
    let month = json!({"month": "2025-10"});
    let look = isp.ok("isp.invoice.run", month.clone()).await;
    assert_eq!(look["invoices"][0]["once"][0]["amount"], iqd(30_000));
    assert_eq!(
        waiting(&isp.ok("isp.customer.get", json!({"id": kawa})).await),
        1
    );
    let mut really = month.clone();
    really["dry_run"] = json!(false);
    let run = isp.ok("isp.invoice.run", really).await;
    let id = run["invoices"][0]["invoice_id"].clone();
    let bill = isp.ok("isp.invoice.get", json!({"id": id})).await;
    let line = list(&bill["lines"])
        .into_iter()
        .find(|line| line["description"] == json!("Installation"))
        .expect("the line");
    assert_eq!(line["amount"], iqd(30_000));
    assert_eq!(
        waiting(&isp.ok("isp.customer.get", json!({"id": kawa})).await),
        0
    );
    // November does not charge it again.
    let november = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": kawa, "month": "2025-11"}),
        )
        .await;
    assert_eq!(november["invoice"]["total"], iqd(35_000));
    // Taken off the draft, it waits again, and comes on the next one.
    isp.ok(
        "isp.invoice.line.remove",
        json!({"invoice_id": id, "line_id": line["id"]}),
    )
    .await;
    assert_eq!(
        waiting(&isp.ok("isp.customer.get", json!({"id": kawa})).await),
        1
    );
    let december = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": kawa, "month": "2025-12"}),
        )
        .await;
    assert_eq!(december["invoice"]["total"], iqd(65_000));
    let charge = detail["next_bill"][0]["id"].clone();
    let err = isp
        .err(
            "isp.next_bill.remove",
            json!({"customer_id": kawa, "id": charge}),
        )
        .await;
    assert!(err.message.contains("on a bill already"), "{}", err.message);
    // And a draft that is withdrawn gives it back.
    isp.ok(
        "isp.invoice.void",
        json!({"id": december["invoice"]["id"], "reason": "too early"}),
    )
    .await;
    // Which is a reason not to change the currency they are billed in.
    let fresh = isp.customer("Fresh", "IQD", json!({})).await;
    let added = isp
        .ok(
            "isp.next_bill.add",
            json!({"customer_id": fresh, "description": "Visit", "amount": iqd(10_000)}),
        )
        .await;
    let err = isp
        .err("isp.customer.save", json!({"id": fresh, "currency": "USD"}))
        .await;
    assert!(
        err.message.contains("waiting for their next bill"),
        "{}",
        err.message
    );
    isp.ok(
        "isp.next_bill.remove",
        json!({"customer_id": fresh, "id": added["charge"]["id"]}),
    )
    .await;
    isp.ok("isp.customer.save", json!({"id": fresh, "currency": "USD"}))
        .await;
    isp.ok(
        "isp.next_bill.remove",
        json!({"customer_id": kawa, "id": charge}),
    )
    .await;
    assert_eq!(
        waiting(&isp.ok("isp.customer.get", json!({"id": kawa})).await),
        0
    );
}

/// A single charge somebody writes a bill for now takes only that charge; what
/// was agreed for the next bill waits for it, or is asked for by naming none.
#[tokio::test]
async fn a_bill_for_one_charge_does_not_sweep_up_what_waits_for_the_next() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    isp.ok(
        "isp.next_bill.add",
        json!({"customer_id": kawa, "description": "Router", "amount": iqd(60_000)}),
    )
    .await;
    let visit = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": kawa,
                   "charge": {"description": "Visit", "amount": iqd(10_000)}}),
        )
        .await;
    assert_eq!(visit["invoice"]["total"], iqd(10_000));
    let rest = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": kawa, "allow_empty": true}),
        )
        .await;
    assert_eq!(rest["invoice"]["total"], iqd(60_000));
}

#[tokio::test]
async fn an_upload_speed_is_on_the_plan_and_on_the_bill_and_moves_no_price() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let save = |upload: i64| {
        json!({"name": "Home 10", "mbit": 10, "upload_mbit": upload, "unit": "per_mbit",
               "price": iqd(3_500)})
    };
    let err = isp.err("isp.tariff.save", save(-2)).await;
    assert!(err.message.contains("upload speed"), "{}", err.message);
    let tariff = isp.ok("isp.tariff.save", save(2)).await["tariff"].clone();
    assert_eq!(tariff["upload_mbit"], json!(2));
    let sold = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": kawa, "tariff_id": tariff["id"], "first_day": "2025-01-01"}),
        )
        .await["subscription"]
        .clone();
    assert_eq!(sold["upload_mbit"], json!(2));
    assert_eq!(sold["price"], iqd(35_000));
    let draft = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": kawa, "month": "2025-10"}),
        )
        .await;
    let line = &draft["invoice"]["lines"][0];
    assert!(
        line["description"]
            .as_str()
            .expect("what it is for")
            .contains("10/2 Mbit/s"),
        "{line:#}"
    );
    // Amended to the same both ways, and the download is not touched.
    let amended = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": sold["id"], "upload_mbit": 0, "first_day": "2025-11-01"}),
        )
        .await;
    assert!(amended["subscription"]["upload_mbit"].is_null());
    assert_eq!(amended["subscription"]["mbit"], json!(10));
    assert_eq!(amended["subscription"]["price"], iqd(35_000));
}

// ------------------------------------------------------------ who owes what

/// The list as somebody works through it on the telephone.
#[tokio::test]
async fn a_promise_whose_day_has_come_is_on_top_and_one_still_to_come_is_last() {
    let isp = Isp::start(false, &[]).await;
    let mut who = Vec::new();
    for (name, minor, due_days_ago) in [
        ("Worst", 90_000, 80),
        ("Late", 35_000, 20),
        ("Not yet due", 500_000, -5),
        ("Promised", 35_000, 70),
    ] {
        let id = isp
            .customer(
                name,
                "IQD",
                json!({"phone": "0750 000 0000", "address": "Ashti 4", "tower": "Tower A"}),
            )
            .await;
        bill(&isp, &id, iqd(minor), due_days_ago).await;
        who.push(id);
    }
    let order = async |isp: &Isp| -> Vec<String> {
        list(&isp.ok("isp.arrears", json!({})).await["customers"].clone())
            .iter()
            .map(|row| row["customer_name"].as_str().expect("a name").to_string())
            .collect()
    };
    assert_eq!(
        order(&isp).await,
        ["Worst", "Promised", "Late", "Not yet due"]
    );
    let promise = |day: Value| json!({"id": who[3], "day": day, "note": "when they are paid"});
    let err = isp
        .err("isp.customer.promise", promise(json!(day(-1))))
        .await;
    assert!(err.message.contains("is over"), "{}", err.message);
    isp.ok("isp.customer.promise", promise(json!(day(3)))).await;
    assert_eq!(
        order(&isp).await,
        ["Worst", "Late", "Not yet due", "Promised"]
    );
    isp.ok("isp.customer.promise", promise(json!(day(0)))).await;
    let report = isp.ok("isp.arrears", json!({})).await;
    assert_eq!(
        order(&isp).await,
        ["Promised", "Worst", "Late", "Not yet due"]
    );
    let row = &report["customers"][0];
    assert_eq!(row["promise"]["in_days"], json!(0));
    assert_eq!(row["promise"]["note"], json!("when they are paid"));
    assert_eq!(row["phone"], json!("0750 000 0000"));
    assert_eq!(row["address"], json!("Ashti 4"));
    assert_eq!(row["tower"], json!("Tower A"));
    assert_eq!(row["overdue"], iqd(35_000));
    let not_yet = &report["customers"][3];
    assert_eq!(not_yet["overdue"], iqd(0));
    assert_eq!(not_yet["outstanding"], iqd(500_000));

    // Paid: and next month's bill does not bring this month's promise back.
    isp.ok(
        "isp.payment.record",
        json!({"customer_id": who[3], "method": "cash", "settles": "oldest_first",
               "amount": iqd(35_000)}),
    )
    .await;
    let draft = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": who[3],
                   "charge": {"description": "Service", "amount": iqd(35_000)}}),
        )
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    isp.ok("isp.invoice.issue", json!({"id": draft["invoice"]["id"]}))
        .await;
    let report = isp.ok("isp.arrears", json!({})).await;
    let row = list(&report["customers"])
        .into_iter()
        .find(|row| row["customer_id"] == json!(who[3]))
        .expect("they owe again");
    assert!(row["promise"].is_null(), "{}", row["promise"]);
    // Taken off by hand.
    isp.ok("isp.customer.promise", json!({"id": who[0], "day": day(2)}))
        .await;
    isp.ok("isp.customer.promise", json!({"id": who[0], "day": null}))
        .await;
    assert_eq!(order(&isp).await[0], "Worst");
}

/// A whole customer: what they owe in the list, and what they have beside it.
#[tokio::test]
async fn money_held_stands_beside_what_is_owed_and_is_not_taken_off_it() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    bill(&isp, &kawa, iqd(35_000), 20).await;
    for amount in [iqd(20_000), usd(1_500)] {
        isp.ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "amount": amount}),
        )
        .await;
    }
    let report = isp.ok("isp.arrears", json!({})).await;
    let row = &report["customers"][0];
    assert_eq!(row["outstanding"], iqd(35_000));
    assert_eq!(row["overdue"], iqd(35_000));
    assert_eq!(row["on_account"], json!([iqd(20_000), usd(1_500)]));
}

// -------------------------------------------------------------- a wrong clock

/// The last entry these books know of, moved so many days from now: what a
/// clock that jumped leaves behind, and the one thing no method can do.
fn last_entry(isp: &Isp, days_from_now: i64) {
    // A minute later, so that midnight between this and the question makes
    // it one day less and never one more.
    let at = now() + days_from_now * DAY_MS + 60_000;
    isp.app
        .store()
        .with(|conn| {
            conn.execute(
                "INSERT INTO kv (key, value) VALUES ('isp.last_entry', ?1)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [at.to_string()],
            )
        })
        .expect("the store");
}

#[tokio::test]
async fn paper_dated_by_a_clock_that_jumped_is_asked_about_first() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    isp.subscribe(&kawa, &tariff, Some(START_OF_2025)).await;
    let deposit = isp
        .ok(
            "isp.deposit.take",
            json!({"customer_id": kawa, "amount": iqd(50_000), "method": "cash"}),
        )
        .await["id"]
        .clone();
    let draft = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": kawa, "month": "2025-10"}),
        )
        .await["invoice"]["id"]
        .clone();
    let papers = [
        (
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000)}),
        ),
        (
            "isp.credit.issue",
            json!({"customer_id": kawa, "reason": "a day without service",
                   "amount": iqd(1_000)}),
        ),
        (
            "isp.deposit.take",
            json!({"customer_id": kawa, "amount": iqd(50_000), "method": "cash"}),
        ),
        ("isp.deposit.give_back", json!({"id": deposit})),
        ("isp.invoice.issue", json!({"id": draft})),
        (
            "isp.invoice.issue",
            json!({"ids": [draft], "dry_run": false}),
        ),
        (
            "isp.invoice.run",
            json!({"month": "2025-11", "dry_run": false, "issue": true}),
        ),
    ];
    for years in [-4 * 365, 4 * 365] {
        for (method, params) in &papers {
            last_entry(&isp, years);
            let err = isp.err(method, params.clone()).await;
            assert_eq!(err.code, "conflict", "{method}: {}", err.message);
            assert!(
                err.message.contains("this computer's clock says"),
                "{method}: {}",
                err.message
            );
            let details = err.details.expect("for the question");
            assert_eq!(details["reason"], json!("clock"), "{method}");
            assert!(details["now"].is_i64() && details["last_entry"].is_i64());
        }
    }
    assert!(list(&isp.ok("isp.payments", json!({})).await).is_empty());
    assert_eq!(
        isp.ok("isp.invoice.get", json!({"id": draft})).await["state"],
        json!("draft"),
        "nothing was written"
    );
    assert_eq!(list(&isp.ok("isp.invoices", json!({})).await).len(), 1);

    // A date somebody typed is not the clock's, and a look writes nothing.
    last_entry(&isp, -4 * 365);
    for params in [
        json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000),
               "at": now() - 3 * DAY_MS}),
        json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000), "dry_run": true}),
    ] {
        isp.ok("isp.payment.record", params).await;
    }
    // Today, typed, is what the clock says all the same.
    let typed = json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000), "at": now()});
    isp.err("isp.payment.record", typed).await;

    // Yes, it is right. And that was the last time it is asked.
    let (method, mut params) = papers[0].clone();
    params["date_confirmed"] = json!(true);
    isp.ok(method, params).await;
    for (method, params) in papers.iter().skip(1) {
        if *method == "isp.invoice.issue" && params.get("id").is_none() {
            continue;
        }
        isp.ok(method, params.clone()).await;
    }
    // A month without an entry is a holiday and no wrong clock.
    last_entry(&isp, -31);
    isp.ok(papers[0].0, papers[0].1.clone()).await;
    last_entry(&isp, -33);
    isp.err(papers[0].0, papers[0].1.clone()).await;
}

/// A new business has no entry to compare with, and is asked nothing.
#[tokio::test]
async fn the_first_paper_of_new_books_is_not_asked_about() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    isp.ok(
        "isp.payment.record",
        json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000)}),
    )
    .await;
}

/// The number on a receipt is counted in its year, and is never given again:
/// a slip that makes 2026 into 2062 would begin that year's numbers.
#[tokio::test]
async fn money_is_not_dated_on_a_day_that_has_not_come() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let take = json!({"customer_id": kawa, "amount": iqd(50_000), "method": "cash"});
    let deposit = isp.ok("isp.deposit.take", take.clone()).await["id"].clone();
    let papers = [
        (
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000)}),
        ),
        (
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000),
                   "dry_run": true}),
        ),
        (
            "isp.credit.issue",
            json!({"customer_id": kawa, "reason": "a day without service",
                   "amount": iqd(1_000)}),
        ),
        ("isp.deposit.take", take),
        ("isp.deposit.give_back", json!({"id": deposit})),
        (
            "isp.deposit.keep",
            json!({"id": deposit, "reason": "the router never came back"}),
        ),
    ];
    let written = isp.audit().len();
    for days in [1, 36 * 365] {
        for (method, params) in &papers {
            let mut params = params.clone();
            params["at"] = json!(now() + days * DAY_MS);
            // Said to be right, it is still a day that has not come.
            params["date_confirmed"] = json!(true);
            let err = isp.err(method, params).await;
            assert_eq!(err.code, "invalid", "{method}: {}", err.message);
            assert!(
                err.message.contains(&day(days)) && err.message.contains(&day(0)),
                "{method} names both days: {}",
                err.message
            );
        }
    }
    assert_eq!(isp.audit().len(), written, "nothing was written");
    let held = isp.ok("isp.deposits", json!({})).await;
    assert_eq!(list(&held).len(), 1, "{held}");
    assert_eq!(held[0]["state"], json!("held"));
    // Any moment of today is today, before it has struck or after.
    let midnight = now() - now().rem_euclid(DAY_MS);
    for at in [midnight, midnight + DAY_MS - 1] {
        // The midnight between the two lines above is the one way this fails.
        let (method, mut params) = papers[0].clone();
        params["at"] = json!(at);
        isp.ok(method, params).await;
    }
}

/// A charge waits for a bill, and somebody without a plan gets none from a
/// run: whoever bills the month is told, or nobody ever asks for the money.
#[tokio::test]
async fn a_run_names_whose_single_charges_it_leaves_waiting() {
    let isp = Isp::start(false, &[]).await;
    let plan = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let billed = isp.customer("Billed Here", "IQD", json!({})).await;
    isp.subscribe(&billed, &plan, Some(START_OF_2025)).await;
    let planless = isp.customer("كاوە عەلی", "IQD", json!({})).await;
    for who in [&billed, &planless] {
        isp.ok(
            "isp.next_bill.add",
            json!({"customer_id": who, "description": "Visit", "amount": iqd(10_000)}),
        )
        .await;
    }
    let said = |run: &Value| {
        list(&run["warnings"])
            .iter()
            .filter_map(|one| one.as_str().map(str::to_string))
            .filter(|one| one.contains("waits for a next bill"))
            .collect::<Vec<_>>()
    };
    let month = json!({"month": "2025-10"});
    for params in [
        month.clone(),
        json!({"month": "2025-10", "dry_run": false}),
        // By name, the one who was asked about.
        json!({"month": "2025-11", "customer_ids": [planless]}),
    ] {
        let run = isp.ok("isp.invoice.run", params).await;
        let words = said(&run);
        assert_eq!(words.len(), 1, "{run:#}");
        assert!(
            words[0].contains("1 customer") && words[0].contains("كاوە عەلی"),
            "{words:?}"
        );
        assert!(!words[0].contains("Billed Here"), "{words:?}");
    }
    // Of the others, a run by name says nothing.
    let other = isp
        .ok(
            "isp.invoice.run",
            json!({"month": "2025-11", "customer_ids": [billed]}),
        )
        .await;
    assert!(said(&other).is_empty(), "{other:#}");
    // On a bill of its own, it waits no longer.
    isp.ok(
        "isp.invoice.draft",
        json!({"customer_id": planless, "allow_empty": true}),
    )
    .await;
    assert!(said(&isp.ok("isp.invoice.run", month).await).is_empty());
}
