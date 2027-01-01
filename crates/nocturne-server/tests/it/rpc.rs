//! `POST /api/rpc`, `/api/health` and `/api/info`.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use crate::support::{TestServer, assert_security_headers, raw, raw_request, within};

const MIB: usize = 1024 * 1024;

#[tokio::test]
async fn successful_calls_and_application_errors_share_one_envelope() {
    let server = TestServer::start().await;

    let (status, reply) = server.rpc("devices.list", Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(reply, json!({"ok": true, "result": []}));

    let (status, reply) = server
        .rpc(
            "devices.create",
            json!({"name": "core-sw1", "address": "10.0.0.1"}),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(reply["ok"], true);
    let created = &reply["result"];
    assert_eq!(created["name"], "core-sw1");
    assert_eq!(created["address"], "10.0.0.1");
    let id = created["id"].as_str().expect("a created device has an id");
    assert!(!id.is_empty());

    let listed = server.call("devices.list", Value::Null).await;
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], id);
    assert_eq!(listed[0]["name"], "core-sw1");

    // The application says no: still 200, because the request was delivered.
    let (status, reply) = server
        .rpc("devices.get", json!({"id": "no-such-device"}))
        .await;
    assert_eq!(status, 200);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "not_found");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(message.contains("no-such-device"), "{message}");
    let fields: Vec<&str> = reply["error"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        fields,
        ["code", "message"],
        "no `details` when there are none"
    );
    assert!(reply.get("result").is_none());

    let (status, reply) = server.rpc("devices.get", json!({"id": 5})).await;
    assert_eq!((status, &reply["error"]["code"]), (200, &json!("invalid")));

    server.shutdown().await;
}

#[tokio::test]
async fn an_unknown_method_is_an_application_error() {
    let server = TestServer::start().await;
    let (status, reply) = server.rpc("devices.teleport", json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "unknown_method");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("devices.teleport")
    );
    server.shutdown().await;
}

#[tokio::test]
async fn params_are_optional_and_the_content_type_is_not_policed() {
    let server = TestServer::start().await;
    let post = |body: &'static str| {
        server
            .http
            .post(server.url("/api/rpc"))
            .bearer_auth(&server.token)
            .body(body)
    };

    // No `params` at all, and no Content-Type (what `curl -d` without -H comes close to).
    let response = post(r#"{"method": "devices.list"}"#).send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_eq!(response.headers()["cache-control"], "no-store");
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"ok": true, "result": []})
    );

    let response = post(r#"{"method": "test.echo", "params": [1, "two", null], "id": 7}"#)
        .header("content-type", "text/plain")
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"ok": true, "result": [1, "two", null]})
    );
    server.shutdown().await;
}

#[tokio::test]
async fn malformed_bodies_are_400_with_the_envelope() {
    let server = TestServer::start().await;
    let bodies = [
        "",
        "{",
        "this is not json",
        r#"{"method": "devices.list"} trailing"#,
        "[]",
        r#""devices.list""#,
        "{}",
        r#"{"params": {}}"#,
        r#"{"method": ""}"#,
        r#"{"method": 42}"#,
        r#"{"method": null, "params": {}}"#,
    ];
    for body in bodies {
        let response = server
            .http
            .post(server.url("/api/rpc"))
            .bearer_auth(&server.token)
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 400, "{body:?}");
        let reply: Value = response.json().await.unwrap();
        assert_eq!(reply["ok"], false, "{body:?}");
        assert_eq!(reply["error"]["code"], "invalid", "{body:?}");
        assert!(
            !reply["error"]["message"].as_str().unwrap().is_empty(),
            "{body:?} needs an explanation"
        );
    }
    // The server is none the worse for it.
    assert_eq!(server.call("devices.list", Value::Null).await, json!([]));
    server.shutdown().await;
}

/// A request body of exactly `size` bytes that is a valid call of `test.echo`.
fn echo_body_of(size: usize) -> String {
    let frame = r#"{"method":"test.echo","params":{"pad":""}}"#;
    let pad = "a".repeat(size - frame.len());
    let body = format!(r#"{{"method":"test.echo","params":{{"pad":"{pad}"}}}}"#);
    assert_eq!(body.len(), size);
    body
}

#[tokio::test]
async fn bodies_up_to_16_mib_are_accepted_and_larger_ones_are_413() {
    let server = TestServer::start().await;
    let send = |body: String| {
        server
            .http
            .post(server.url("/api/rpc"))
            .bearer_auth(&server.token)
            .header("content-type", "application/json")
            .body(body)
            .send()
    };

    let response = within("the 16 MiB call", send(echo_body_of(16 * MIB)))
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let reply: Value = response.json().await.unwrap();
    assert_eq!(reply["ok"], true);
    let frame_len = r#"{"method":"test.echo","params":{"pad":""}}"#.len();
    assert_eq!(
        reply["result"]["pad"].as_str().unwrap().len(),
        16 * MIB - frame_len,
        "the whole body arrived"
    );

    let response = within("the oversized call", send(echo_body_of(16 * MIB + 1)))
        .await
        .unwrap();
    assert_eq!(response.status(), 413);
    let reply: Value = response.json().await.unwrap();
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "invalid");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("16 MiB")
    );

    // Without a declared length the limit is enforced while reading.
    let chunks = (0..17).map(|_| Ok::<_, std::io::Error>(vec![b' '; MIB]));
    let response = within(
        "the oversized streamed call",
        server
            .http
            .post(server.url("/api/rpc"))
            .bearer_auth(&server.token)
            .body(reqwest::Body::wrap_stream(futures::stream::iter(chunks)))
            .send(),
    )
    .await
    .unwrap();
    assert_eq!(response.status(), 413);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "invalid"
    );

    assert_eq!(server.call("devices.list", Value::Null).await, json!([]));
    server.shutdown().await;
}

#[tokio::test]
async fn a_panicking_method_is_a_500_and_the_server_keeps_serving() {
    let server = TestServer::start().await;
    let (status, reply) = server.rpc("test.panic", Value::Null).await;
    assert_eq!(status, 500);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "internal");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("test.panic")
    );

    assert_eq!(server.call("devices.list", Value::Null).await, json!([]));
    assert_eq!(
        server.call("test.panic", json!({"really": false})).await,
        Value::Null
    );
    server.shutdown().await;
}

#[tokio::test]
async fn a_call_runs_to_completion_even_if_the_client_hangs_up() {
    let server = TestServer::start().await;
    let mut events = server.app.subscribe();

    let body =
        r#"{"method": "test.sleep", "params": {"ms": 300, "then_publish": "test.finished"}}"#;
    let request = raw_request(
        "POST",
        "/api/rpc",
        &[
            ("Host", &server.host()),
            ("Authorization", &format!("Bearer {}", server.token)),
        ],
        body,
    );
    let mut stream = TcpStream::connect(server.addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    // Give the request time to arrive, then walk away before the call is done.
    tokio::time::sleep(Duration::from_millis(100)).await;
    drop(stream);

    let finished = within("the abandoned call to finish", async {
        loop {
            let event = events.recv().await.unwrap();
            if event.topic == "test.finished" {
                return event;
            }
        }
    })
    .await;
    assert_eq!(finished.payload, json!({"slept_ms": 300}));
    server.shutdown().await;
}

#[tokio::test]
async fn only_post_reaches_the_rpc_endpoint() {
    let server = TestServer::start().await;
    for method in [
        reqwest::Method::GET,
        reqwest::Method::PUT,
        reqwest::Method::DELETE,
    ] {
        let response = server
            .http
            .request(method.clone(), server.url("/api/rpc"))
            .bearer_auth(&server.token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 405, "{method}");
        assert_eq!(response.headers()["allow"], "POST", "{method}");
        let reply: Value = response.json().await.unwrap();
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["code"], "invalid");
    }
    server.shutdown().await;
}

#[tokio::test]
async fn health_needs_no_token_and_says_nothing_about_the_data() {
    let server = TestServer::start().await;
    server
        .call(
            "devices.create",
            json!({"name": "sw1", "address": "10.0.0.1"}),
        )
        .await;

    let response = server
        .http
        .get(server.url("/api/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "application/json");
    assert_security_headers(
        |name| {
            response
                .headers()
                .get(name)
                .map(|value| value.to_str().unwrap().to_string())
        },
        "/api/health",
    );
    let health: Value = response.json().await.unwrap();
    // The package version, as cargo knows it.
    assert_eq!(
        health,
        json!({"status": "ok", "version": env!("CARGO_PKG_VERSION")})
    );

    let head = server
        .http
        .head(server.url("/api/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.bytes().await.unwrap().len(), 0);

    let post = server
        .http
        .post(server.url("/api/health"))
        .send()
        .await
        .unwrap();
    assert_eq!(post.status(), 405);
    server.shutdown().await;
}

#[tokio::test]
async fn info_lists_the_version_and_every_method() {
    let server = TestServer::start().await;
    let response = server
        .http
        .get(server.url("/api/info"))
        .bearer_auth(&server.token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let info: Value = response.json().await.unwrap();
    let fields: Vec<&str> = info
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(fields, ["version", "methods"]);
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));

    // Straight from the application, not through the server.
    let expected: Vec<Value> = server.app.methods().into_iter().map(Value::from).collect();
    assert_eq!(info["methods"], Value::Array(expected));
    let methods = info["methods"].as_array().unwrap();
    for known in ["devices.list", "devices.create", "devices.get", "test.echo"] {
        assert!(methods.contains(&json!(known)), "{known} is missing");
    }
    server.shutdown().await;
}

#[tokio::test]
async fn unknown_api_paths_are_404_not_the_web_page() {
    let server = TestServer::start().await;
    for path in [
        "/api",
        "/api/",
        "/api/nope",
        "/api/rpc/extra",
        "/api/v2/rpc",
    ] {
        let response = raw(
            server.addr,
            raw_request("GET", path, &[("Host", &server.host())], ""),
        )
        .await;
        assert_eq!(response.status, 404, "{path}");
        assert_eq!(
            response.header("content-type"),
            Some("application/json"),
            "{path}"
        );
        let reply = response.json();
        assert_eq!(reply["ok"], false, "{path}");
        assert_eq!(reply["error"]["code"], "not_found", "{path}");
    }
    server.shutdown().await;
}

/// A browser sends a request again, without a word to the page, when the kept
/// connection under it breaks before the answer has begun.
#[tokio::test]
async fn a_change_the_browser_sends_twice_is_carried_out_once() {
    let server = TestServer::start().await;
    let authorization = format!("Bearer {}", server.token);
    let host = server.host();
    let name = [
        ("Host", host.as_str()),
        ("Authorization", authorization.as_str()),
        ("X-Nocturne-Call", "4f2a"),
    ];

    // The first connection is gone while the server is still at work.
    let slow = json!({"method": "test.sleep", "params": {"ms": 500, "then_publish": "slept"}});
    let mut events = server.events("topics=slept").await;
    let mut first = TcpStream::connect(server.addr).await.unwrap();
    first
        .write_all(raw_request("POST", "/api/rpc", &name, &slow.to_string()).as_bytes())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    drop(first);
    let again = raw(
        server.addr,
        raw_request("POST", "/api/rpc", &name, &slow.to_string()),
    )
    .await;
    assert_eq!(
        again.json(),
        json!({"ok": true, "result": {"slept_ms": 500}})
    );
    crate::support::next_event(&mut events).await;
    assert!(
        tokio::time::timeout(
            Duration::from_secs(1),
            crate::support::next_event(&mut events)
        )
        .await
        .is_err(),
        "it ran a second time"
    );

    // And after it has ended, with something that stays.
    let create = |call: &str, name: &str| {
        server
            .http
            .post(server.url("/api/rpc"))
            .bearer_auth(&server.token)
            .header("X-Nocturne-Call", call)
            .body(
                json!({"method": "devices.create", "params": {"name": name, "address": "10.0.0.1"}})
                    .to_string(),
            )
            .send()
    };
    let first: Value = json_of(create("a", "sw1").await.unwrap()).await;
    let second: Value = json_of(create("a", "sw1").await.unwrap()).await;
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(second, first);
    let devices = server.call("devices.list", Value::Null).await;
    assert_eq!(devices.as_array().unwrap().len(), 1);

    // The same again on purpose is a call of its own; a name for two calls is a mistake.
    let third = json_of(create("b", "sw1").await.unwrap()).await;
    assert_ne!(third, first);
    let mixed_up = create("a", "sw2").await.unwrap();
    assert_eq!(mixed_up.status(), 400);
    assert_eq!(create("no spaces", "sw3").await.unwrap().status(), 400);
    server.shutdown().await;
}

/// By the name of the first call nothing is carried out again, and nobody reads
/// what it answered while the vault was open.
#[tokio::test]
async fn once_the_vault_is_locked_no_answer_from_before_is_given_again() {
    let server = TestServer::start().await;
    let create = || async {
        let response = server
            .http
            .post(server.url("/api/rpc"))
            .bearer_auth(&server.token)
            .header("X-Nocturne-Call", "before")
            .body(
                json!({"method": "devices.create", "params": {"name": "sw1", "address": "10.0.0.1"}})
                    .to_string(),
            )
            .send()
            .await
            .unwrap();
        (response.status().as_u16(), json_of(response).await)
    };
    let first = create().await;
    assert_eq!(first.1["ok"], true, "{first:?}");
    server
        .call(
            "vault.set_password",
            json!({"new": "correct horse battery"}),
        )
        .await;
    assert_eq!(create().await, first, "an open vault changes nothing");

    server.call("vault.lock", Value::Null).await;
    crate::support::within("the answer to go", async {
        while create().await.0 == 200 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    let (status, body) = create().await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (409, &json!("timeout")),
        "{body}"
    );
    let devices = server.call("devices.list", Value::Null).await;
    assert_eq!(devices.as_array().unwrap().len(), 1);
    server.shutdown().await;
}

/// A name that no method has keeps no secret.
#[tokio::test]
async fn the_methods_whose_answers_are_not_kept_exist() {
    let names: Vec<&str> = include_str!("../../src/calls.rs")
        .split_once("// The secret answers begin here.")
        .and_then(|(_, rest)| rest.split_once("// The secret answers end here."))
        .expect("the list is between its two marks")
        .0
        .split('"')
        .filter(|word| word.contains('.'))
        .collect();
    assert!(names.len() > 10, "{names:?}");
    let methods = crate::support::test_app().methods();
    let missing: Vec<&&str> = names
        .iter()
        .filter(|name| !methods.contains(name))
        .collect();
    assert!(missing.is_empty(), "no method has these names: {missing:?}");
}

async fn json_of(response: reqwest::Response) -> Value {
    serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
}

/// `reads` or `changes` of the one list that the page and these tests share.
fn methods_listed_as(kind: &str) -> Vec<String> {
    let lists: Value = serde_json::from_str(include_str!("../../../../ui/src/api/methods.json"))
        .expect("methods.json is JSON");
    serde_json::from_value(lists[kind].clone()).expect("a list of names")
}

/// The page gives a read up and asks it anew; a change it waits for, and never
/// sends again. Somebody has to say of each method which of the two it is.
#[tokio::test]
async fn every_method_is_said_to_read_or_to_change() {
    let (reads, changes) = (methods_listed_as("reads"), methods_listed_as("changes"));
    let both: Vec<&String> = reads.iter().filter(|name| changes.contains(name)).collect();
    assert!(both.is_empty(), "these stand in both lists: {both:?}");
    for list in [&reads, &changes] {
        assert!(list.is_sorted_by(|a, b| a < b), "sorted, and each once");
    }
    let all = crate::support::test_app().methods();
    let stale: Vec<&String> = reads.iter().chain(&changes).filter(|n| !all.iter().any(|m| m == n)).collect();
    assert!(stale.is_empty(), "STALE {stale:?}");
    let neither: Vec<String> = crate::support::test_app()
        .methods()
        .into_iter()
        .map(|name| name.to_string())
        // `test_app` has three of its own.
        .filter(|name| !name.starts_with("test."))
        .filter(|name| !reads.contains(name) && !changes.contains(name))
        .collect();
    assert!(
        neither.is_empty(),
        "ui/src/api/methods.json does not know these methods: {neither:?}. Put each under `reads` \
         if it only reads (it writes no audit entry and starts no job, so it may be asked twice), \
         and under `changes` if it may change anything or if you are not sure. If it hands out a \
         password, a key or text in clear, add it to SECRET_ANSWERS in \
         crates/nocturne-server/src/calls.rs as well."
    );
}

/// What may be asked twice must change nothing. A name that this build does not
/// have (the other edition's, or one that lands later) does no harm.
#[tokio::test]
async fn what_the_page_takes_for_a_read_leaves_no_trace() {
    let names = methods_listed_as("reads");
    let server = TestServer::start().await;
    let methods = server.app.methods();

    let before = server.call("audit.list", json!({"limit": 500})).await;
    let jobs = server.call("jobs.list", json!({})).await;
    for name in names
        .iter()
        .filter(|name| methods.iter().any(|method| method == name))
    {
        // Most refuse an empty question; whatever does not must change nothing.
        let _ = server.app.rpc(name, json!({})).await;
    }
    assert_eq!(
        server.call("audit.list", json!({"limit": 500})).await,
        before,
        "one of them was written down as a change"
    );
    assert_eq!(server.call("jobs.list", json!({})).await, jobs);
    server.shutdown().await;
}
