//! What this feature says is said to a person. No sentence of it names a
//! field, a method or an id, an amount has its currency, and a day is a date.
//!
//! One test reads the crate's source, because a sentence nobody has provoked
//! yet is exactly the one that goes unread until a customer is waiting; the
//! other reads the trail of a working day.

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::{Isp, START_OF_2025, list};
use serde_json::{Value, json};

/// The part of a source file that ends up in the program: no comments, no SQL
/// comments, and nothing from its unit tests.
fn spoken(text: &str) -> Vec<(usize, &str)> {
    text.lines()
        .enumerate()
        .take_while(|(_, line)| !line.starts_with("#[cfg(test)]"))
        .map(|(index, line)| (index + 1, line))
        .filter(|(_, line)| {
            let line = line.trim_start();
            !line.starts_with("//") && !line.starts_with("--")
        })
        .collect()
}

#[test]
fn no_sentence_holds_a_programmers_word() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut read = 0;
    for entry in std::fs::read_dir(src).expect("the crate's source directory") {
        let path = entry.expect("a file").path();
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        read += 1;
        let text = std::fs::read_to_string(&path).expect("a source file");
        for (number, line) in spoken(&text) {
            // A field, a method or a value in backticks is how a programmer
            // says it to another; "minor units" is what this crate stores and
            // not what anybody pays with.
            for word in ["`", "minor unit", "(s)"] {
                assert!(
                    !line.contains(word),
                    "{}:{number} says {word:?} to a person: {line}",
                    path.display()
                );
            }
        }
    }
    assert!(read >= 12, "every module is read, and {read} were");
}

/// Every document of a working day, and then the trail of it, line by line.
#[tokio::test]
async fn the_trail_of_a_day_has_dates_currencies_and_no_id_but_the_customers() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Kawa Market", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    let mut ids: BTreeSet<String> = BTreeSet::from([tariff.clone()]);
    let mut remember = |value: &Value| {
        if let Some(id) = value.as_str() {
            ids.insert(id.to_string());
        }
    };
    let plan = isp
        .ok(
            "isp.subscription.create",
            json!({"customer_id": customer, "tariff_id": tariff, "first_day": "2025-01-01"}),
        )
        .await["subscription"]["id"]
        .clone();
    remember(&plan);
    let draft = isp
        .ok(
            "isp.invoice.draft",
            json!({"customer_id": customer, "month": "2025-11"}),
        )
        .await["invoice"]
        .clone();
    remember(&draft["id"]);
    let more = isp
        .ok(
            "isp.invoice.line.add",
            json!({"invoice_id": draft["id"], "description": "Cable",
                   "amount": {"currency": "IQD", "minor": 10_000}}),
        )
        .await;
    isp.ok(
        "isp.invoice.line.remove",
        json!({"invoice_id": draft["id"], "line_id": more["lines"][1]["id"]}),
    )
    .await;
    remember(&more["lines"][1]["id"]);
    isp.ok(
        "isp.invoice.line.add",
        json!({"invoice_id": draft["id"], "round_to": 250}),
    )
    .await;
    let issued = isp
        .ok("isp.invoice.issue", json!({"id": draft["id"]}))
        .await;
    let number = issued["number"].as_str().expect("a number").to_string();
    let dollars = isp
        .ok(
            "isp.payment.record",
            json!({"customer_id": customer, "invoice_id": issued["id"], "method": "cash",
                   "amount": {"currency": "USD", "minor": 1_000},
                   "conversion": {"from": "USD", "to": "IQD", "rate": 1_320}}),
        )
        .await["payment"]
        .clone();
    remember(&dollars["id"]);
    isp.ok(
        "isp.payment.void",
        json!({"id": dollars["id"], "reason": "wrong rate"}),
    )
    .await;
    isp.ok(
        "isp.payment.record",
        json!({"customer_id": customer, "method": "cash",
               "amount": {"currency": "IQD", "minor": 50_000}}),
    )
    .await;
    let credit = isp
        .ok(
            "isp.credit.issue",
            json!({"customer_id": customer, "reason": "two days without service",
                   "amount": {"currency": "IQD", "minor": 2_333}}),
        )
        .await["credit"]
        .clone();
    remember(&credit["id"]);
    isp.ok(
        "isp.credit.allocate",
        json!({"id": credit["id"], "invoice_id": issued["id"]}),
    )
    .await;
    isp.ok(
        "isp.credit.void",
        json!({"id": credit["id"], "reason": "agreed otherwise"}),
    )
    .await;
    let replaced = isp
        .ok(
            "isp.invoice.reissue",
            json!({"id": issued["id"], "reason": "wrong name"}),
        )
        .await;
    remember(&replaced["draft"]["id"]);
    isp.ok(
        "isp.invoice.void",
        json!({"id": replaced["draft"]["id"], "reason": "not needed"}),
    )
    .await;
    isp.ok(
        "isp.invoice.run",
        json!({"month": "2025-12", "dry_run": false, "issue": true}),
    )
    .await;
    let amended = isp
        .ok(
            "isp.subscription.amend",
            json!({"id": plan, "mbit": 100, "first_day": "2026-01-01"}),
        )
        .await["subscription"]["id"]
        .clone();
    remember(&amended);
    isp.ok(
        "isp.subscription.end",
        json!({"id": amended, "last_day": "2026-01-05"}),
    )
    .await;
    isp.ok("isp.subscription.end", json!({"id": amended, "undo": true}))
        .await;
    isp.ok(
        "isp.customer.state",
        json!({"id": customer, "state": "cancelled"}),
    )
    .await;
    let link = isp
        .ok(
            "isp.link.save",
            json!({"name": "Tower feed", "capacity_mbit": 1_000, "cost_period": "monthly",
                   "cost_per_mbit": {"currency": "USD", "minor": 100}}),
        )
        .await["link"]["id"]
        .clone();
    remember(&link);
    isp.ok("isp.link.delete", json!({"id": link})).await;

    let trail: Vec<(String, String)> = isp
        .audit()
        .into_iter()
        .filter(|(action, _)| action.starts_with("isp."))
        .collect();
    assert!(trail.len() >= 18, "the day is in the trail: {trail:#?}");
    for (action, message) in &trail {
        for id in &ids {
            assert!(!message.contains(id), "{action} names an id: {message}");
        }
        // A moment written as a number is ten digits and more; no amount of
        // this day is.
        let longest = message
            .split(|letter: char| !letter.is_ascii_digit())
            .map(str::len)
            .max()
            .unwrap_or_default();
        assert!(
            longest < 10,
            "{action} says a moment as a number: {message}"
        );
        assert!(!message.contains('`'), "{action}: {message}");
        assert!(!message.contains("monthly"), "{action}: {message}");
    }
    let said = |action: &str| -> Vec<&str> {
        trail
            .iter()
            .filter(|(known, _)| known == action)
            .map(|(_, message)| message.as_str())
            .collect()
    };
    // Every amount is in a currency.
    for action in [
        "isp.tariff.save",
        "isp.subscription.create",
        "isp.subscription.amend",
        "isp.invoice.draft",
        "isp.invoice.line.add",
        "isp.invoice.issue",
        "isp.invoice.run",
        "isp.invoice.void",
        "isp.payment.record",
        "isp.payment.void",
        "isp.credit.issue",
        "isp.credit.allocate",
        "isp.credit.void",
        "isp.link.save",
    ] {
        let messages = said(action);
        assert!(!messages.is_empty(), "{action} is audited");
        for message in messages {
            assert!(
                message.contains(" IQD") || message.contains(" USD"),
                "{action} says an amount and not of what: {message}"
            );
        }
    }
    // A bill is dated and named by its number, wherever it is spoken of.
    assert!(
        said("isp.invoice.issue")[0].contains(&number)
            && said("isp.invoice.issue")[0].contains(", due 20"),
        "{:?}",
        said("isp.invoice.issue")
    );
    assert!(
        said("isp.payment.record")
            .iter()
            .any(|message| message.contains(&format!("against invoice {number}"))),
        "{:?}",
        said("isp.payment.record")
    );
    assert!(
        said("isp.credit.allocate")[0].contains(&number),
        "{:?}",
        said("isp.credit.allocate")
    );
}

/// The refusals somebody meets at the counter, read as they are shown.
#[tokio::test]
async fn a_refusal_names_the_bill_by_its_number_and_never_by_an_id() {
    let isp = Isp::start(false, &[]).await;
    let customer = isp.customer("Kawa Market", "IQD", json!({})).await;
    let other = isp.customer("Somebody Else", "IQD", json!({})).await;
    let tariff = isp
        .tariff("Home 50", 50, "flat", 35_000, "IQD", "monthly")
        .await;
    isp.subscribe(&customer, &tariff, Some(START_OF_2025)).await;
    let month = json!({"customer_id": customer, "month": "2025-12"});
    let draft = isp.ok("isp.invoice.draft", month.clone()).await["invoice"]["id"].clone();
    // While it is a draft it has no number, and is called what it is.
    let err = isp.err("isp.invoice.draft", month.clone()).await;
    assert!(
        err.message.contains("already has a draft for that period"),
        "{}",
        err.message
    );
    let details = err.details.clone().expect("the bill it means");
    assert_eq!(details["invoice_id"], draft, "a screen can link to it");
    let issued = isp.ok("isp.invoice.issue", json!({"id": draft})).await;
    let number = issued["number"].as_str().expect("a number").to_string();
    let mut said = vec![isp.err("isp.invoice.draft", month).await.message];
    said.push(
        isp.err("isp.invoice.issue", json!({"id": draft}))
            .await
            .message,
    );
    said.push(
        isp.err(
            "isp.payment.record",
            json!({"customer_id": other, "invoice_id": draft, "method": "cash",
                   "amount": {"currency": "IQD", "minor": 1_000}}),
        )
        .await
        .message,
    );
    for message in &said {
        assert!(message.contains(&number), "{message}");
        assert!(
            !message.contains(draft.as_str().expect("an id")),
            "{message}"
        );
    }
    // Something that is not there is not called by what was typed for it.
    for (method, params) in [
        ("isp.customer.get", json!({"id": "zzzz"})),
        ("isp.invoice.get", json!({"id": "zzzz"})),
        ("isp.subscription.end", json!({"id": "zzzz"})),
        ("isp.payment.void", json!({"id": "zzzz", "reason": "x"})),
        ("isp.credit.void", json!({"id": "zzzz", "reason": "x"})),
    ] {
        let err = isp.err(method, params).await;
        assert_eq!(err.code, "not_found", "{method}");
        assert!(!err.message.contains("zzzz"), "{method}: {}", err.message);
        assert_eq!(
            err.details.expect("the id is for whoever asked")["id"],
            json!("zzzz")
        );
    }
    assert_eq!(list(&isp.ok("isp.invoices", json!({})).await).len(), 1);
}
