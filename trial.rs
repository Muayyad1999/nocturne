
/// Nobody is told that somebody was first when that somebody is themselves.
#[tokio::test]
async fn an_acknowledgement_the_browser_sends_twice_is_not_told_about_itself() {
    let server = TestServer::start().await;
    for during in [false, true] {
        let alert = server
            .call(
                "alerts.raise",
                json!({"severity": "critical", "title": "x", "dedup_key": during.to_string()}),
            )
            .await;
        let ack = |call: &str| {
            server
                .http
                .post(server.url("/api/rpc"))
                .bearer_auth(&server.token)
                .header("X-Nocturne-Call", format!("{call}-{during}"))
                .body(
                    json!({"method": "alerts.ack", "params":
                        {"id": alert["id"], "author": "Omar", "note": "mine", "seen": null}})
                    .to_string(),
                )
                .send()
        };
        let (first, again) = if during {
            let (first, again) = tokio::join!(ack("one"), ack("one"));
            (first.unwrap(), again.unwrap())
        } else {
            let first = ack("one").await.unwrap();
            (first, ack("one").await.unwrap())
        };
        let (first, again): (Value, Value) = (json_of(first).await, json_of(again).await);
        assert_eq!(first["ok"], true, "{first}");
        assert_eq!(again, first);
        // Somebody else, or the same person on purpose, is a call of its own.
        let other: Value = json_of(ack("two").await.unwrap()).await;
        assert_eq!(other["error"]["code"], "conflict", "{other}");
        assert_eq!(other["error"]["details"]["by"], "Omar");
    }
    server.shutdown().await;
}
