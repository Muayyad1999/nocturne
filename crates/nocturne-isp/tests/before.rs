//! Books written by the version before, opened with this one.
//!
//! One payment could be for one bill then, and the payment itself said which.
//! Now one receipt settles several, and what it settles is a record of its
//! own, so every old payment is given one when the books are opened
//! (`db::init`). Nobody may notice: `fixtures/books-of-before.json` is the
//! database a server built from `main` at f3f692d wrote, row for row — bills
//! paid whole, in part and beyond their total, in the other currency with and
//! without rounding, twice on one bill, on account, credited, void — and what
//! that server answered about it. The customers in it are made up.

mod common;

use nocturne_app::testing::Lab;
use pretty_assertions::assert_eq;
use rusqlite::types::Value as Cell;
use serde_json::{Value, json};

fn books() -> Value {
    serde_json::from_str(include_str!("fixtures/books-of-before.json")).expect("the old books")
}

/// The application, started on those books as an update would start it.
async fn opened(books: &Value) -> Lab {
    let mut builder = nocturne_app::testing::builder();
    builder
        .store()
        .with(|conn| {
            for statement in books["schema"].as_array().expect("the tables") {
                conn.execute_batch(statement.as_str().expect("a statement"))?;
            }
            for (table, rows) in books["rows"].as_object().expect("the rows") {
                for row in rows.as_array().expect("rows") {
                    let row = row.as_object().expect("a row");
                    let names: Vec<&str> = row.keys().map(String::as_str).collect();
                    let cells = row.values().map(|cell| match cell {
                        Value::Number(number) => Cell::Integer(number.as_i64().expect("whole")),
                        Value::String(text) => Cell::Text(text.clone()),
                        Value::Null => Cell::Null,
                        other => panic!("{table} holds {other}"),
                    });
                    conn.execute(
                        &format!(
                            "INSERT OR REPLACE INTO {table} ({}) VALUES ({})",
                            names.join(", "),
                            vec!["?"; names.len()].join(", ")
                        ),
                        rusqlite::params_from_iter(cells),
                    )?;
                }
            }
            Ok(())
        })
        .expect("the old books are there");
    nocturne_isp::init(&mut builder);
    nocturne_app::testing::lab(builder, &[]).await
}

/// What it said then, it says now. It may say more: fields have come since.
fn same(then: &Value, now: &Value, at: &str) {
    /// How late something is moves with the clock and not with the version,
    /// and nothing of a customer's line is measured in this test.
    const MOVES: [&str; 4] = ["days_overdue", "oldest_days", "as_of", "usage"];
    // What a report says about itself may be worded better; a note somebody
    // wrote on a payment, which is a row of a list, may not.
    let about_itself = |key: &str| key == "note" && !at.contains('[');
    match (then, now) {
        (Value::Object(then), Value::Object(now)) => {
            for (key, value) in then {
                if MOVES.contains(&key.as_str()) || about_itself(key) {
                    continue;
                }
                let found = now
                    .get(key)
                    .unwrap_or_else(|| panic!("{at}.{key} is gone; it was {value}"));
                same(value, found, &format!("{at}.{key}"));
            }
        }
        (Value::Array(then), Value::Array(now)) => {
            assert_eq!(then.len(), now.len(), "how many there are in {at}");
            // The arrears are a list to work through now, in an order of their
            // own; who is on it and with what is what may not change.
            let ordered = |rows: &[Value]| {
                let mut rows = rows.to_vec();
                if at == "arrears.customers" {
                    rows.sort_by_key(|row| {
                        row["customer_id"].to_string() + &row["currency"].to_string()
                    });
                }
                rows
            };
            for (index, (then, now)) in ordered(then).iter().zip(&ordered(now)).enumerate() {
                same(then, now, &format!("{at}[{index}]"));
            }
        }
        _ => assert_eq!(then, now, "{at}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn books_of_the_version_before_read_the_same_in_every_list_report_and_balance() {
    let books = books();
    let lab = opened(&books).await;
    for (name, asked) in books["answers"].as_object().expect("the answers") {
        let now = lab
            .app
            .rpc(
                asked["method"].as_str().expect("a method"),
                asked["params"].clone(),
            )
            .await
            .unwrap_or_else(|err| panic!("{name}: {err}"));
        same(&asked["result"], &now, name);
    }
}

/// The id of the one payment of before that says this of itself.
fn payment(books: &Value, says: impl Fn(&Value) -> bool) -> Value {
    let found: Vec<&Value> = books["answers"]["payments"]["result"]
        .as_array()
        .expect("payments")
        .iter()
        .filter(|payment| says(payment))
        .collect();
    assert_eq!(found.len(), 1, "one payment like that");
    found[0].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn money_from_before_can_be_moved_like_any_other() {
    let books = books();
    let lab = opened(&books).await;
    let app = &lab.app;
    let bill = async |id: &Value| {
        app.rpc("isp.invoice.get", json!({"id": id}))
            .await
            .expect("the bill")
    };

    // 30,000 stood against a bill of 25,000, and the 5,000 too much with it.
    // Taken off, all of it is on account, and it can pay another bill.
    let over = payment(&books, |p| p["amount"]["minor"] == json!(30_000));
    assert_eq!(
        bill(&over["invoice_id"]).await["outstanding"]["minor"],
        json!(-5_000)
    );
    app.rpc(
        "isp.payment.take_back",
        json!({"id": over["id"], "reason": "another month was meant"}),
    )
    .await
    .expect("taken off");
    assert_eq!(
        bill(&over["invoice_id"]).await["outstanding"]["minor"],
        json!(25_000)
    );
    let settled = app
        .rpc(
            "isp.payment.settle",
            json!({"id": over["id"], "settles": "oldest_first"}),
        )
        .await
        .expect("set against what is due longest");
    assert_eq!(
        settled["payments"][0]["on_account"]["minor"],
        json!(0),
        "{settled}"
    );

    // Opened again, as at every start, nothing is settled a second time: not
    // what was taken off, and not what stands.
    let before = app
        .rpc("isp.payments", json!({"limit": 200}))
        .await
        .expect("the payments");
    nocturne_isp::db::init(app.store()).expect("opened again");
    let after = app
        .rpc("isp.payments", json!({"limit": 200}))
        .await
        .expect("the payments");
    assert_eq!(before, after);
}
