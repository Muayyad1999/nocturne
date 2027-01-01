//! Money as it comes in: one receipt for several bills, what is left on
//! account, and the day's cash.
//!
//! What a split comes to is held against a reckoning of this file's own, done
//! in whole numbers and sharing nothing with the engine.

mod common;

use common::{DAY_MS, Isp, assert_money_is_integer, drained, list};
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

/// A bill of exactly this much that fell due so many days ago, and its id.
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
        json!({"id": id, "issued_at": due - DAY_MS, "due_at": due}),
    )
    .await;
    id
}

async fn owed(isp: &Isp, invoice: &str) -> i64 {
    isp.ok("isp.invoice.get", json!({"id": invoice})).await["outstanding"]["minor"]
        .as_i64()
        .expect("a sum")
}

async fn on_account(isp: &Isp, customer: &str) -> Vec<Value> {
    list(
        &isp.ok("isp.customer.get", json!({"id": customer})).await["balance"]["on_account"].clone(),
    )
}

/// The fault this delivery came from: three months paid at once were three
/// payments, three receipts and three rows of the day's cash.
#[tokio::test]
async fn three_months_paid_at_once_are_one_receipt_with_one_number() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let november = bill(&isp, &kawa, iqd(35_000), 5).await;
    let september = bill(&isp, &kawa, iqd(35_000), 65).await;
    let october = bill(&isp, &kawa, iqd(40_000), 35).await;

    let asked = json!({"customer_id": kawa, "method": "cash", "settles": "oldest_first",
                       "amount": iqd(100_000)});
    // First as it would be, which writes nothing.
    let mut look = asked.clone();
    look["dry_run"] = json!(true);
    let seen = isp.ok("isp.payment.record", look).await;
    assert_eq!(seen["dry_run"], json!(true));
    assert_eq!(seen["payment"]["id"], json!(""));
    assert!(seen["payment"]["number"].is_null(), "no number is used up");
    assert_eq!(
        seen["split"]
            .as_array()
            .expect("the bills")
            .iter()
            .map(|row| (
                row["invoice_id"].as_str().expect("an id").to_string(),
                row["settles"]["minor"].as_i64().expect("a sum"),
                row["leaves"]["minor"].as_i64().expect("a sum"),
            ))
            .collect::<Vec<_>>(),
        [
            (september.clone(), 35_000, 0),
            (october.clone(), 40_000, 0),
            (november.clone(), 25_000, 10_000),
        ],
        "the oldest debt first, whichever was written first"
    );
    assert_eq!(seen["pays_all"], iqd(110_000));
    assert_eq!(seen["left"], iqd(0));
    assert!(list(&isp.ok("isp.payments", json!({})).await).is_empty());
    assert_eq!(owed(&isp, &september).await, 35_000);

    // And then as it is, which is the same.
    let done = isp.ok("isp.payment.record", asked).await;
    assert_money_is_integer(&done, "isp.payment.record");
    assert_eq!(done["split"], seen["split"]);
    let payment = &done["payment"];
    let number = payment["number"].as_str().expect("a number");
    assert!(number.starts_with("R-"), "{number}");
    assert_eq!(list(&payment["settles"]).len(), 3);
    assert_eq!(payment["on_account"], iqd(0));
    assert!(payment["invoice_id"].is_null(), "it is for three");
    assert_eq!(owed(&isp, &september).await, 0);
    assert_eq!(owed(&isp, &october).await, 0);
    assert_eq!(owed(&isp, &november).await, 10_000);
    assert_eq!(list(&isp.ok("isp.payments", json!({})).await).len(), 1);
    // Each bill knows the receipt, and how much of it is its own.
    let invoice = isp.ok("isp.invoice.get", json!({"id": october})).await;
    assert_eq!(invoice["payments"][0]["number"], json!(number));
    let of_it = list(&invoice["payments"][0]["settles"])
        .into_iter()
        .find(|one| one["invoice_id"] == json!(october))
        .expect("its part");
    assert_eq!(of_it["settled"], iqd(40_000));
    assert_eq!(of_it["invoice_number"], invoice["number"]);

    // The next one is the next number.
    let next = isp
        .ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "amount": iqd(5_000)}),
        )
        .await;
    assert_ne!(next["payment"]["number"], json!(number));
}

#[tokio::test]
async fn the_bills_can_be_named_with_how_much_of_each() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let other = isp.customer("Other", "IQD", json!({})).await;
    let first = bill(&isp, &kawa, iqd(35_000), 65).await;
    let second = bill(&isp, &kawa, iqd(35_000), 35).await;
    let theirs = bill(&isp, &other, iqd(35_000), 35).await;
    let record = |settles: Value, amount: Value| json!({"customer_id": kawa, "method": "cash", "settles": settles, "amount": amount});

    let refused = [
        (
            json!([{"invoice_id": first, "amount": iqd(40_000)}]),
            iqd(40_000),
            "stands on account",
        ),
        (
            json!([{"invoice_id": first, "amount": iqd(30_000)},
                   {"invoice_id": second, "amount": iqd(30_000)}]),
            iqd(50_000),
            "does not come to that",
        ),
        (
            json!([{"invoice_id": first}, {"invoice_id": first}]),
            iqd(50_000),
            "named twice",
        ),
        (
            json!([{"invoice_id": first, "amount": usd(100)}]),
            iqd(50_000),
            "is said in that currency",
        ),
        (
            json!([{"invoice_id": theirs}]),
            iqd(50_000),
            "another customer",
        ),
        (json!("newest_first"), iqd(50_000), "oldest_first"),
    ];
    for (settles, amount, says) in refused {
        let err = isp
            .err("isp.payment.record", record(settles.clone(), amount))
            .await;
        assert!(err.message.contains(says), "{settles}: {}", err.message);
    }
    assert!(list(&isp.ok("isp.payments", json!({})).await).is_empty());

    // The newer one whole, part of the older, and the rest on account.
    let done = isp
        .ok(
            "isp.payment.record",
            record(
                json!([{"invoice_id": second}, {"invoice_id": first, "amount": iqd(10_000)}]),
                iqd(50_000),
            ),
        )
        .await;
    assert_eq!(done["left"], iqd(5_000));
    assert!(
        done["warnings"][0]
            .as_str()
            .expect("a word about it")
            .contains("stands on account"),
        "{}",
        done["warnings"]
    );
    assert_eq!(owed(&isp, &first).await, 25_000);
    assert_eq!(owed(&isp, &second).await, 0);
    assert_eq!(on_account(&isp, &kawa).await, [iqd(5_000)]);

    // A bill with nothing left to pay takes no money.
    let err = isp
        .err(
            "isp.payment.record",
            record(json!([{"invoice_id": second}]), iqd(1_000)),
        )
        .await;
    assert_eq!(err.code, "conflict");
    assert!(err.message.contains("nothing is owed"), "{}", err.message);
}

/// 50,000 dinars for a bill of 35,000 used to be 15,000 that could not be
/// used for anything.
#[tokio::test]
async fn money_on_account_is_set_against_a_bill_and_taken_back() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let first = bill(&isp, &kawa, iqd(35_000), 30).await;
    let receipt = isp
        .ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "invoice_id": first, "method": "cash",
                   "amount": iqd(50_000), "at": now() - 20 * DAY_MS}),
        )
        .await["payment"]
        .clone();
    assert_eq!(receipt["on_account"], iqd(15_000));
    isp.ok(
        "isp.payment.record",
        json!({"customer_id": kawa, "method": "transfer", "amount": iqd(8_000),
               "at": now() - 10 * DAY_MS}),
    )
    .await;
    assert_eq!(on_account(&isp, &kawa).await, [iqd(23_000)]);
    // Nothing to set it against yet.
    let err = isp
        .err("isp.payment.settle", json!({"customer_id": kawa}))
        .await;
    assert!(err.message.contains("nothing is owed"), "{}", err.message);

    let second = bill(&isp, &kawa, iqd(20_000), 1).await;
    let mut events = isp.app.subscribe();
    let look = isp
        .ok(
            "isp.payment.settle",
            json!({"customer_id": kawa, "dry_run": true}),
        )
        .await;
    assert_eq!(look["on_account"], iqd(23_000));
    assert_eq!(look["left"], iqd(3_000));
    assert_eq!(owed(&isp, &second).await, 20_000, "a look changes nothing");
    assert!(drained(&mut events).is_empty());
    let set = isp
        .ok("isp.payment.settle", json!({"customer_id": kawa}))
        .await;
    assert_money_is_integer(&set, "isp.payment.settle");
    assert_eq!(set["split"], look["split"]);
    assert_eq!(list(&set["payments"]).len(), 2);
    assert_eq!(
        set["payments"][0]["id"], receipt["id"],
        "the money that came first is used first"
    );
    assert_eq!(set["payments"][0]["on_account"], iqd(0));
    assert_eq!(set["payments"][1]["on_account"], iqd(3_000));
    assert_eq!(owed(&isp, &second).await, 0);
    assert_eq!(on_account(&isp, &kawa).await, [iqd(3_000)]);
    let said = drained(&mut events);
    let changed = said
        .iter()
        .find(|(topic, _)| topic == "isp.payments.changed")
        .expect("a screen hears of it");
    assert_eq!(changed.1["change"], json!("settled"));
    assert_eq!(changed.1["invoice_ids"], json!([second]));
    assert_eq!(changed.1["customer_ids"], json!([kawa]));

    // No money came in by it.
    let received = isp
        .ok("isp.payments.totals", json!({"since": now() - DAY_MS}))
        .await;
    assert_eq!(received["payments"], json!(0));

    // The wrong bill: taken back with a reason, and only from that one.
    let part = list(&set["payments"][0]["settles"])
        .into_iter()
        .find(|one| one["invoice_id"] == json!(second))
        .expect("its part");
    let take = json!({"id": receipt["id"], "settlement_id": part["id"]});
    let err = isp.err("isp.payment.take_back", take.clone()).await;
    assert!(err.message.contains("needs a reason"), "{}", err.message);
    let mut why = take;
    why["reason"] = json!("it was for the router");
    let back = isp.ok("isp.payment.take_back", why.clone()).await;
    assert_eq!(back["payment"]["on_account"], iqd(15_000));
    assert_eq!(back["invoices"][0]["outstanding"], iqd(15_000));
    assert_eq!(owed(&isp, &first).await, 0, "the other stays paid");
    let trail = list(&back["payment"]["settles"]);
    assert_eq!(trail.len(), 2, "what was taken back is still to be read");
    assert!(trail.iter().any(|one| one["state"] == json!("taken_back")
        && one["reason"] == json!("it was for the router")));
    assert_eq!(
        isp.err("isp.payment.take_back", why).await.code,
        "conflict",
        "once"
    );
    assert_eq!(on_account(&isp, &kawa).await, [iqd(18_000)]);

    // Part of it, against part of the bill.
    let part = isp
        .ok(
            "isp.payment.settle",
            json!({"id": receipt["id"], "amount": iqd(4_000),
                   "settles": [{"invoice_id": second}]}),
        )
        .await;
    assert_eq!(part["left"], iqd(11_000));
    assert_eq!(owed(&isp, &second).await, 11_000);
    for (params, says) in [
        (
            json!({"id": receipt["id"], "amount": iqd(99_000)}),
            "less than",
        ),
        (
            json!({"id": receipt["id"], "customer_id": kawa}),
            "one payment, or one customer",
        ),
        (
            json!({"customer_id": kawa, "currency": "USD"}),
            "nothing in USD",
        ),
    ] {
        let err = isp.err("isp.payment.settle", params).await;
        assert!(err.message.contains(says), "{}", err.message);
    }
}

#[tokio::test]
async fn a_bill_its_money_was_taken_off_says_so_and_can_be_voided() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let wrong = bill(&isp, &kawa, iqd(25_000), 1).await;
    let paid = isp
        .ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "invoice_id": wrong,
                   "amount": iqd(25_000)}),
        )
        .await;
    isp.ok(
        "isp.payment.take_back",
        json!({"id": paid["payment"]["id"], "reason": "the bill is wrong"}),
    )
    .await;

    let after = isp.ok("isp.invoice.get", json!({"id": wrong})).await;
    assert_eq!(after["paid"], iqd(0));
    assert_eq!(after["outstanding"], iqd(25_000));
    let history = list(&after["payments"]);
    assert_eq!(history.len(), 1, "what it was paid by is still to be read");
    let part = &history[0]["settles"][0];
    assert_eq!(
        (&part["invoice_id"], &part["state"], &part["reason"]),
        (
            &json!(wrong),
            &json!("taken_back"),
            &json!("the bill is wrong")
        )
    );

    // History is no reason to keep a bill that nothing pays any more.
    let voided = isp
        .ok(
            "isp.invoice.void",
            json!({"id": wrong, "reason": "the bill is wrong"}),
        )
        .await;
    assert_eq!(voided["state"], json!("void"));
    assert_eq!(on_account(&isp, &kawa).await, [iqd(25_000)]);
}

#[tokio::test]
async fn voiding_a_receipt_takes_back_all_it_settled() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let first = bill(&isp, &kawa, iqd(35_000), 65).await;
    let second = bill(&isp, &kawa, iqd(35_000), 35).await;
    let receipt = isp
        .ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "settles": "oldest_first",
                   "amount": iqd(75_000)}),
        )
        .await["payment"]
        .clone();
    // A bill somebody paid is not withdrawn from under them.
    let err = isp
        .err(
            "isp.invoice.void",
            json!({"id": second, "reason": "mistake"}),
        )
        .await;
    assert!(
        err.message.contains("off this invoice first"),
        "{}",
        err.message
    );

    let mut events = isp.app.subscribe();
    let voided = isp
        .ok(
            "isp.payment.void",
            json!({"id": receipt["id"], "reason": "the notes were false"}),
        )
        .await;
    assert_eq!(voided["state"], json!("void"));
    assert_eq!(voided["on_account"], iqd(0));
    assert_eq!(owed(&isp, &first).await, 35_000);
    assert_eq!(owed(&isp, &second).await, 35_000);
    assert!(on_account(&isp, &kawa).await.is_empty());
    let (_, changed) = drained(&mut events)
        .into_iter()
        .find(|(topic, _)| topic == "isp.payments.changed")
        .expect("the event");
    assert_eq!(changed["invoice_ids"], json!([first, second]));
    for (method, params) in [
        ("isp.payment.settle", json!({"id": receipt["id"]})),
        (
            "isp.payment.take_back",
            json!({"id": receipt["id"], "reason": "x"}),
        ),
    ] {
        let err = isp.err(method, params).await;
        assert_eq!(err.code, "conflict", "{method}");
        assert!(err.message.contains("is void"), "{method}: {}", err.message);
    }
    // Now it can be withdrawn.
    isp.ok(
        "isp.invoice.void",
        json!({"id": second, "reason": "mistake"}),
    )
    .await;
}

/// Money in one currency for bills in another, at a typed rate.
#[tokio::test]
async fn dinars_pay_dollar_bills_at_the_rate_that_was_typed() {
    let isp = Isp::start(false, &[]).await;
    let zana = isp.customer("Zana Hotel", "USD", json!({})).await;
    for days in [65, 35, 5] {
        bill(&isp, &zana, usd(3_333), days).await;
    }
    let rate = json!({"from": "USD", "to": "IQD", "rate": 1_500});
    // Without one there is a refusal a screen can tell from the others.
    let mut asked = json!({"customer_id": zana, "method": "cash", "settles": "oldest_first",
                           "currency": "IQD", "dry_run": true});
    let err = isp.err("isp.payment.record", asked.clone()).await;
    assert_eq!(err.details.expect("which")["reason"], json!("rate"));
    asked["conversion"] = rate.clone();
    // What they come to, before anybody has said how much there is.
    let look = isp.ok("isp.payment.record", asked.clone()).await;
    assert_eq!(
        look["pays_all"],
        iqd(149_985),
        "99.99 dollars at 1,500, and not three roundings of 33.33"
    );
    assert_eq!(look["left"], iqd(0));
    // People hand over 150,000. That is worth 100 dollars, one cent of which
    // no bill asks for.
    asked["dry_run"] = json!(false);
    asked["amount"] = iqd(150_000);
    let done = isp.ok("isp.payment.record", asked).await;
    let used: i64 = list(&done["payment"]["settles"])
        .iter()
        .map(|one| one["amount"]["minor"].as_i64().expect("a sum"))
        .sum();
    assert_eq!(used, 149_985);
    assert_eq!(done["left"], iqd(15));
    for one in list(&done["payment"]["settles"]) {
        assert_eq!(one["settled"], usd(3_333));
        assert_eq!(one["conversion"]["rate"], json!(1_500));
    }
    // What came in is dinars.
    let day = isp
        .ok("isp.payments.totals", json!({"since": now() - DAY_MS}))
        .await;
    assert_eq!(day["received"], json!([iqd(150_000)]));

    // Money on account in dinars goes on a dollar bill at a rate too.
    bill(&isp, &zana, usd(1), 1).await;
    let err = isp
        .err("isp.payment.settle", json!({"customer_id": zana}))
        .await;
    assert_eq!(err.details.expect("which")["reason"], json!("rate"));
    let set = isp
        .ok(
            "isp.payment.settle",
            json!({"customer_id": zana, "conversion": rate}),
        )
        .await;
    assert_eq!(set["left"], iqd(0));
    // And a rate where there is nothing to convert is a slip.
    for params in [
        json!({"customer_id": zana, "method": "cash", "amount": usd(100), "conversion": rate}),
        json!({"customer_id": zana, "method": "cash", "amount": iqd(100), "conversion": rate}),
    ] {
        assert_eq!(isp.err("isp.payment.record", params).await.code, "invalid");
    }
}

/// A bill worth less than the smallest coin it is paid in.
#[tokio::test]
async fn a_bill_is_never_paid_with_nothing() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    bill(&isp, &kawa, iqd(5), 1).await;
    let done = isp
        .ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "method": "cash", "settles": "oldest_first",
                   "amount": usd(1),
                   "conversion": {"from": "USD", "to": "IQD", "rate": 1_500}}),
        )
        .await;
    assert_eq!(done["payment"]["settles"][0]["settled"], iqd(5));
    assert_eq!(done["payment"]["settles"][0]["amount"], usd(1));
    assert_eq!(done["left"], usd(0));
}

/// A generator of its own (splitmix64): the seed is the whole story.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> i64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        i64::try_from((z ^ (z >> 31)) % sides).expect("small")
    }
}

/// Nearest whole number, halves away from nothing.
fn nearest(numerator: i128, denominator: i128) -> i64 {
    i64::try_from((numerator * 2 + denominator) / (denominator * 2)).expect("small")
}

/// Payments of every size, in both currencies, for bills in both, set and
/// taken back at random, against books kept here. Whatever the order: a bill
/// is never paid beyond its total, no dinar is used twice or lost, and what
/// is on account is what came in less what the bills used.
#[tokio::test]
async fn no_money_is_lost_or_used_twice_whatever_is_paid_set_and_taken_back() {
    /// Cents of a dollar that so many dinars are worth, and the other way.
    fn worth(amount: i64, from_usd: bool, rate: i64) -> i64 {
        if from_usd {
            nearest(i128::from(amount) * i128::from(rate), 100)
        } else {
            nearest(i128::from(amount) * 100, i128::from(rate))
        }
    }

    let isp = Isp::start(false, &[]).await;
    let mut dice = Dice(5720);
    for round in 0..40 {
        let in_usd = dice.roll(2) == 0;
        let billed = if in_usd { usd } else { iqd };
        let who = isp
            .customer(
                &format!("C{round}"),
                if in_usd { "USD" } else { "IQD" },
                json!({}),
            )
            .await;
        // Their bills: id and what is still owed, by this book.
        let mut bills: Vec<(String, i64)> = Vec::new();
        for days in [90, 60, 30, 10] {
            let total = if in_usd {
                1 + dice.roll(9_000)
            } else {
                250 * (1 + dice.roll(300))
            };
            bills.push((bill(&isp, &who, billed(total), days).await, total));
        }
        // What is on account, in cents and in dinars.
        let (mut cents, mut dinars) = (0_i64, 0_i64);
        for step in 0..8 {
            let what = format!("round {round}, step {step}");
            let pay_usd = dice.roll(3) == 0;
            let rate = 1_300 + 10 * dice.roll(40);
            let amount = if pay_usd {
                1 + dice.roll(20_000)
            } else {
                1 + dice.roll(120_000)
            };
            let paid = if pay_usd { usd(amount) } else { iqd(amount) };
            let mut asked = json!({"customer_id": who, "method": "cash", "amount": paid});
            let open: i64 = bills.iter().map(|(_, left)| left).sum();
            if dice.roll(4) > 0 && open > 0 {
                asked["settles"] = json!("oldest_first");
                if pay_usd != in_usd {
                    asked["conversion"] = json!({"from": "USD", "to": "IQD", "rate": rate});
                    if worth(amount, pay_usd, rate) == 0 {
                        isp.err("isp.payment.record", asked).await;
                        continue;
                    }
                }
            }
            let done = isp.ok("isp.payment.record", asked.clone()).await;
            let settles = list(&done["payment"]["settles"]);
            let mut used = 0;
            if asked.get("settles").is_some() {
                let value = if pay_usd == in_usd {
                    amount
                } else {
                    worth(amount, pay_usd, rate)
                };
                // The oldest bill first, as far as it goes.
                let mut rest = value;
                let mut parts = settles.iter();
                for (id, left) in &mut bills {
                    let takes = rest.min(*left);
                    if takes == 0 {
                        continue;
                    }
                    let part = parts.next().expect("a part for every bill paid");
                    assert_eq!(part["invoice_id"], json!(id), "{what}");
                    assert_eq!(part["settled"], billed(takes), "{what}");
                    let uses = part["amount"]["minor"].as_i64().expect("a sum");
                    assert!(uses >= 0, "{what}");
                    used += uses;
                    *left -= takes;
                    rest -= takes;
                }
                assert!(parts.next().is_none(), "{what}");
                // All the money when the bills took all it is worth, and
                // otherwise what they took is worth, to the nearest.
                let settled = value - rest;
                let should = if rest == 0 {
                    amount
                } else if pay_usd == in_usd {
                    settled
                } else {
                    worth(settled, in_usd, rate).min(amount)
                };
                // (A bill smaller than one coin takes the coin.)
                let give = i64::from(rest > 0 && pay_usd != in_usd);
                assert!(
                    (used - should).abs() <= give,
                    "{what}: {used} for {should} of {amount}"
                );
            } else {
                assert!(settles.is_empty());
            }
            if pay_usd {
                cents += amount - used;
            } else {
                dinars += amount - used;
            }
            // Now and then one is taken back, or the receipt is void.
            match dice.roll(5) {
                0 if !settles.is_empty() => {
                    isp.ok(
                        "isp.payment.take_back",
                        json!({"id": done["payment"]["id"], "reason": "the wrong bill"}),
                    )
                    .await;
                    for part in &settles {
                        let (_, left) = bills
                            .iter_mut()
                            .find(|(id, _)| json!(id) == part["invoice_id"])
                            .expect("one of theirs");
                        *left += part["settled"]["minor"].as_i64().expect("a sum");
                    }
                    if pay_usd {
                        cents += used;
                    } else {
                        dinars += used;
                    }
                }
                1 => {
                    isp.ok(
                        "isp.payment.void",
                        json!({"id": done["payment"]["id"], "reason": "a slip"}),
                    )
                    .await;
                    for part in &settles {
                        let (_, left) = bills
                            .iter_mut()
                            .find(|(id, _)| json!(id) == part["invoice_id"])
                            .expect("one of theirs");
                        *left += part["settled"]["minor"].as_i64().expect("a sum");
                    }
                    if pay_usd {
                        cents -= amount - used;
                    } else {
                        dinars -= amount - used;
                    }
                }
                // The money in the bills' own currency is used up.
                2 => {
                    let open: i64 = bills.iter().map(|(_, left)| left).sum();
                    let held = if in_usd { cents } else { dinars };
                    if open > 0 && held > 0 {
                        isp.ok(
                            "isp.payment.settle",
                            json!({"customer_id": who,
                                   "currency": if in_usd { "USD" } else { "IQD" }}),
                        )
                        .await;
                        let mut rest = held;
                        for (_, left) in &mut bills {
                            let takes = rest.min(*left);
                            *left -= takes;
                            rest -= takes;
                        }
                        if in_usd {
                            cents = rest;
                        } else {
                            dinars = rest;
                        }
                    }
                }
                _ => {}
            }
            let mut expected = Vec::new();
            if dinars != 0 {
                expected.push(iqd(dinars));
            }
            if cents != 0 {
                expected.push(usd(cents));
            }
            assert_eq!(on_account(&isp, &who).await, expected, "{what}");
            for (id, left) in &bills {
                assert_eq!(owed(&isp, id).await, *left, "{what}");
            }
        }
    }
}

/// The day's cash: who took what, and how it came in.
#[tokio::test]
async fn the_days_cash_is_added_up_by_the_way_of_paying_and_by_who_took_it() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let invoice = bill(&isp, &kawa, iqd(35_000), 3).await;
    let midday = now() - 3 * DAY_MS;
    let mut ids = Vec::new();
    for (method, by, amount, at) in [
        ("Cash", "Sara", iqd(35_000), midday),
        ("cash", "Azad", iqd(20_000), midday),
        ("cash", "Azad", usd(5_000), midday),
        ("FastPay", "", iqd(10_000), midday),
        ("cash", "Azad", iqd(7_000), midday - 3 * DAY_MS),
        ("cash", "Azad", iqd(999), midday),
    ] {
        let done = isp
            .ok(
                "isp.payment.record",
                json!({"customer_id": kawa, "method": method, "taken_by": by,
                       "amount": amount, "at": at}),
            )
            .await;
        ids.push(done["payment"]["id"].clone());
    }
    isp.ok(
        "isp.payment.void",
        json!({"id": ids[5], "reason": "counted twice"}),
    )
    .await;
    let day = json!({"since": midday - DAY_MS / 2, "until": midday + DAY_MS / 2});
    let all = isp.ok("isp.payments.totals", day.clone()).await;
    assert_money_is_integer(&all, "isp.payments.totals");
    assert_eq!(all["received"], json!([iqd(65_000), usd(5_000)]));
    assert_eq!(all["payments"], json!(4), "the void one is not money");
    assert_eq!(list(&all["by_method"]).len(), 2, "{}", all["by_method"]);
    assert_eq!(
        all["by_method"][0]["received"],
        json!([iqd(55_000), usd(5_000)]),
        "Cash and cash are one way of paying"
    );
    let people: Vec<(String, i64)> = list(&all["by_person"])
        .iter()
        .map(|row| {
            (
                row["name"].as_str().expect("a name").to_string(),
                row["received"][0]["minor"].as_i64().expect("a sum"),
            )
        })
        .collect();
    assert_eq!(
        people,
        [
            (String::new(), 10_000),
            ("Azad".to_string(), 20_000),
            ("Sara".to_string(), 35_000)
        ]
    );
    // Filtered to one way, the ways to choose from are still all there.
    let mut cash = day.clone();
    cash["method"] = json!("cash");
    cash["taken_by"] = json!("azad");
    let cash = isp.ok("isp.payments.totals", cash).await;
    assert_eq!(cash["received"], json!([iqd(20_000), usd(5_000)]));
    assert_eq!(list(&cash["by_person"]).len(), 2);
    let mut nobody = day.clone();
    nobody["taken_by"] = json!("");
    assert_eq!(list(&isp.ok("isp.payments", nobody).await).len(), 1);

    // Setting it against a bill a day later changes nothing of that day,
    // and is no money of today's.
    isp.ok("isp.payment.settle", json!({"customer_id": kawa}))
        .await;
    assert_eq!(owed(&isp, &invoice).await, 0);
    assert_eq!(isp.ok("isp.payments.totals", day.clone()).await, all);
    let revenue = isp
        .ok(
            "isp.revenue",
            json!({"since": midday - DAY_MS / 2, "until": midday + DAY_MS / 2}),
        )
        .await;
    assert_eq!(
        revenue["received"],
        json!([iqd(65_000), usd(5_000)]),
        "{revenue:#}"
    );
}

/// Two people at two desks take the same customer's money in the same second.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_desks_at_once_do_not_pay_one_bill_twice() {
    let isp = Isp::start(false, &[]).await;
    for round in 0..8 {
        let who = isp.customer(&format!("C{round}"), "IQD", json!({})).await;
        let invoice = bill(&isp, &who, iqd(35_000), 3).await;
        isp.ok(
            "isp.payment.record",
            json!({"customer_id": who, "method": "cash", "amount": iqd(20_000)}),
        )
        .await;
        let pay = json!({"customer_id": who, "method": "cash", "settles": "oldest_first",
                         "amount": iqd(35_000)});
        let (a, b, c) = tokio::join!(
            isp.rpc("isp.payment.record", pay.clone()),
            isp.rpc("isp.payment.record", pay.clone()),
            isp.rpc("isp.payment.settle", json!({"customer_id": who})),
        );
        let numbers: Vec<Value> = [a, b]
            .into_iter()
            .map(|done| done.expect("money is always taken")["payment"]["number"].clone())
            .collect();
        assert_ne!(numbers[0], numbers[1]);
        if let Err(err) = c {
            assert_eq!(err.code, "conflict", "{err}");
        }
        assert_eq!(owed(&isp, &invoice).await, 0);
        assert_eq!(
            on_account(&isp, &who).await,
            [iqd(20_000 + 70_000 - 35_000)],
            "round {round}"
        );
    }
}

/// A sum and the list behind it are of the same payments, in any alphabet.
#[tokio::test]
async fn every_sum_of_the_day_finds_its_payments_again() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    for (method, by, minor) in [
        ("Cash", "Şêrko", 1_000),
        ("cash", "şêrko", 2_000),
        ("Éspèces", "SARA", 4_000),
        ("éspèces", "Sara", 8_000),
        ("نەختی", "", 16_000),
    ] {
        isp.ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "amount": iqd(minor), "method": method, "taken_by": by}),
        )
        .await;
    }
    let all = isp.ok("isp.payments.totals", json!({})).await;
    for (sums, filter) in [("by_method", "method"), ("by_person", "taken_by")] {
        let mut whole = 0;
        for row in list(&all[sums]) {
            let sum = row["received"][0]["minor"].as_i64().expect("a sum");
            whole += sum;
            if row["name"] == json!("") {
                continue;
            }
            let found: i64 = list(&isp.ok("isp.payments", json!({filter: row["name"]})).await)
                .iter()
                .map(|payment| payment["amount"]["minor"].as_i64().expect("an amount"))
                .sum();
            assert_eq!(found, sum, "{sums}: {row}");
        }
        assert_eq!(whole, 31_000, "{sums}: {all:#}");
    }
}

/// What is left of a receipt when a part of it was taken off already.
#[tokio::test]
async fn voiding_a_receipt_after_a_part_was_taken_back_leaves_every_bill_owed() {
    let isp = Isp::start(false, &[]).await;
    let kawa = isp.customer("Kawa Market", "IQD", json!({})).await;
    let first = bill(&isp, &kawa, iqd(35_000), 60).await;
    let second = bill(&isp, &kawa, iqd(35_000), 30).await;
    let receipt = isp
        .ok(
            "isp.payment.record",
            json!({"customer_id": kawa, "amount": iqd(70_000), "method": "cash",
                   "settles": "oldest_first"}),
        )
        .await["payment"]
        .clone();
    isp.ok(
        "isp.payment.take_back",
        json!({"id": receipt["settles"][0]["id"], "reason": "the other month was meant"}),
    )
    .await;
    assert_eq!(owed(&isp, &first).await, 35_000);
    assert_eq!(owed(&isp, &second).await, 0);
    isp.ok(
        "isp.payment.void",
        json!({"id": receipt["id"], "reason": "the note was false"}),
    )
    .await;
    assert_eq!(owed(&isp, &first).await, 35_000);
    assert_eq!(owed(&isp, &second).await, 35_000);
    assert!(on_account(&isp, &kawa).await.is_empty());
    for (method, params) in [
        (
            "isp.payment.void",
            json!({"id": receipt["id"], "reason": "x"}),
        ),
        (
            "isp.payment.settle",
            json!({"id": receipt["id"], "settles": "oldest_first"}),
        ),
        (
            "isp.payment.take_back",
            json!({"id": receipt["settles"][1]["id"], "reason": "x"}),
        ),
    ] {
        let err = isp.err(method, params).await;
        assert_eq!(err.code, "conflict", "{method}: {}", err.message);
    }
}
