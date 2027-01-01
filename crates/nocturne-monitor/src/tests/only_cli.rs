//! A device that is neither pinged nor read over SNMP, only logged in to.
//! It is polled every minute and logged in to every five, so in four polls
//! of five nobody asks it anything. Counting those as polls it had not
//! answered called a healthy switch down three minutes after every login.
//!
//! The switch here is real enough to log in to: its command line answers on
//! a Telnet port of this machine. Only the clock is the test's.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use nocturne_app::App;
use nocturne_app::testing::FakeDevice;
use nocturne_transport::Output;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::live::{CLI_PROFILE, summary};
use crate::db::collections;
use crate::model::DeviceRecord;
use crate::state::MonitorState;
use crate::testing::{FakeProbe, FakeSnmp, ManualClock, epoch};

const MINUTE: Duration = Duration::from_secs(60);
const MINUTE_MS: i64 = 60_000;

/// The switch's Telnet port.
struct Console {
    port: u16,
    logins: Arc<AtomicUsize>,
    refusing: Arc<AtomicBool>,
}

impl Console {
    async fn open(switch: FakeDevice) -> Console {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let console = Console {
            port: listener.local_addr().expect("its number").port(),
            logins: Arc::default(),
            refusing: Arc::default(),
        };
        let (logins, refusing) = (console.logins.clone(), console.refusing.clone());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                logins.fetch_add(1, Ordering::SeqCst);
                // Hung up on at once is what a switch does whose lines are
                // all taken, and what is left of one that is restarting.
                if !refusing.load(Ordering::SeqCst) {
                    tokio::spawn(serve(switch.clone(), socket));
                }
            }
        });
        console
    }

    /// How often somebody has tried.
    fn logins(&self) -> usize {
        self.logins.load(Ordering::SeqCst)
    }

    fn refuse(&self, refuse: bool) {
        self.refusing.store(refuse, Ordering::SeqCst);
    }
}

async fn serve(switch: FakeDevice, socket: TcpStream) {
    let (writer, mut reader) = switch.connection().split();
    let (mut from, mut to) = socket.into_split();
    let typed = async {
        let mut buffer = [0; 512];
        while let Ok(read @ 1..) = from.read(&mut buffer).await {
            // Over Telnet a line ends with CR LF or CR NUL. The carriage return
            // is the Enter; what follows it taken for a second one would
            // answer the question for the password with nothing.
            let bytes: Vec<u8> = buffer[..read]
                .iter()
                .copied()
                .filter(|byte| !matches!(byte, 0 | b'\n'))
                .collect();
            if writer.send(bytes).await.is_err() {
                break;
            }
        }
    };
    let shown = async {
        while let Some(Output::Data(bytes)) = reader.recv().await {
            if to.write_all(&bytes).await.is_err() {
                break;
            }
        }
    };
    tokio::select! {
        () = typed => {}
        () = shown => {}
    }
}

struct Switch {
    app: App,
    id: String,
    clock: Arc<ManualClock>,
    /// What the clock said when the test began.
    began: i64,
    console: Console,
}

impl Switch {
    async fn new() -> Switch {
        let began = epoch();
        let clock = Arc::new(ManualClock::new(began));
        let mut builder = nocturne_app::testing::builder();
        crate::init(&mut builder);
        builder.state(MonitorState::fake(
            clock.clone(),
            Arc::new(FakeProbe::default()),
            Arc::new(FakeSnmp::default()),
        ));
        let lab = nocturne_app::testing::lab(builder, &[]).await;
        nocturne_app::profiles::save(&lab.app, CLI_PROFILE).expect("the profile loads");
        for rule in crate::rules::list(&lab.app).expect("the rules") {
            lab.app
                .rpc(
                    "alerts.rules.save",
                    json!({"id": rule.id, "enabled": rule.id == "builtin.device_down"}),
                )
                .await
                .expect("the rule is kept");
        }
        let fake = FakeDevice::new("ACCESS1");
        fake.with(|state| {
            state
                .outputs
                .insert("show interfaces summary".into(), summary(1_000_000));
            state.outputs.insert(
                "show system uptime".into(),
                "Device uptime 100000 seconds\n".into(),
            );
        });
        let console = Console::open(fake).await;
        let id = lab
            .app
            .rpc(
                "devices.create",
                json!({"name": "ACCESS1", "address": "127.0.0.1", "port": console.port,
                       "transport": "telnet", "profile": "test_cli_counters",
                       "credential_id": lab.credential_id,
                       "monitor": {"enabled": true, "icmp": false, "snmp": false,
                                   "interval_s": 60}}),
            )
            .await
            .expect("the device")["id"]
            .as_str()
            .expect("its id")
            .to_string();
        Switch {
            app: lab.app,
            id,
            clock,
            began,
            console,
        }
    }

    async fn rpc(&self, method: &str, params: Value) -> Value {
        self.app
            .rpc(method, params)
            .await
            .unwrap_or_else(|err| panic!("{method}: {err}"))
    }

    /// A poll in its turn, as the scheduler makes it.
    async fn poll(&self) {
        let poll = crate::poll::poll_device(&self.app, &self.id)
            .await
            .expect("the device can be polled");
        crate::rules::evaluate(&self.app, &poll).await;
    }

    async fn poll_after(&self, wait: Duration) {
        self.clock.advance(wait);
        self.poll().await;
    }

    async fn view(&self) -> Value {
        self.rpc("monitor.device", json!({"device_id": self.id}))
            .await
    }

    fn record(&self) -> DeviceRecord {
        self.app
            .store()
            .get(collections::DEVICES, &self.id)
            .expect("the store answers")
            .expect("the device has been polled")
    }

    async fn reachable(&self) -> Value {
        self.rpc("devices.get", json!({"id": self.id})).await["state"]["reachable"].clone()
    }

    async fn open_alerts(&self) -> Vec<Value> {
        self.rpc("alerts.list", json!({"state": "open"}))
            .await
            .as_array()
            .cloned()
            .expect("a list")
    }

    async fn alerts(&self) -> usize {
        self.rpc("alerts.list", json!({}))
            .await
            .as_array()
            .map_or(0, Vec::len)
    }

    /// What was written down of whether it answers, oldest first.
    fn seen(&self) -> Vec<f64> {
        let store = self.app.store();
        let series = store.series_id(&self.id, "up", "").expect("the series");
        store
            .samples_query(
                series,
                self.began - MINUTE_MS,
                self.began + 86_400_000,
                5_000,
            )
            .expect("the samples")
            .into_iter()
            .map(|point| point.avg)
            .collect()
    }
}

#[tokio::test]
async fn a_poll_that_asked_nobody_is_no_verdict() {
    let switch = Switch::new().await;
    switch.poll().await;
    let before = switch.view().await;
    assert_eq!(before["state"]["reachable"], json!(true), "{before:#}");
    assert_eq!(before["sources"]["cli"]["ok"], json!(true));
    let known = switch.record();

    let mut events = switch.app.subscribe();
    switch.poll_after(MINUTE).await;
    assert_eq!(switch.console.logins(), 1, "nobody logged in again");

    let after = switch.view().await;
    for what in ["down", "state", "health", "interfaces", "sources"] {
        assert_eq!(after[what], before[what], "`{what}` is as it was");
    }
    let record = switch.record();
    assert_eq!(record.failures, known.failures);
    assert_eq!(record.up_since, known.up_since);
    assert_eq!(record.last_ok_at, known.last_ok_at);
    assert_eq!(switch.seen(), [1.0], "nothing seen, nothing written");
    assert_eq!(switch.alerts().await, 0);

    let mut said = Vec::new();
    while let Ok(event) = events.try_recv() {
        said.push((event.topic.clone(), event.payload["ok"].clone()));
    }
    assert_eq!(
        said,
        [("monitor.polled".to_string(), Value::Null)],
        "a poll took place, and neither `true` nor `false` came of it"
    );
}

#[tokio::test]
async fn a_device_read_only_over_the_cli_every_five_minutes_stays_up_in_between() {
    let switch = Switch::new().await;
    switch.poll().await;
    for minute in 1..60 {
        switch.poll_after(MINUTE).await;
        assert_eq!(
            switch.reachable().await,
            json!(true),
            "it answered at its last login, {} minutes ago",
            minute % 5
        );
    }
    assert_eq!(
        switch.console.logins(),
        12,
        "every five minutes for an hour"
    );
    assert_eq!(switch.seen(), [1.0; 12], "seen up each time it was asked");
    assert_eq!(switch.record().failures, 0);
    assert_eq!(switch.alerts().await, 0, "nobody was woken");
}

#[tokio::test]
async fn a_device_read_only_over_the_cli_that_stops_answering_is_called_down() {
    let switch = Switch::new().await;
    switch.poll().await;
    switch.console.refuse(true);
    for _ in 1..5 {
        switch.poll_after(MINUTE).await;
    }
    assert_eq!(
        switch.reachable().await,
        json!(true),
        "nobody has asked since, so nobody knows"
    );

    // The next login is due, and fails. One failed login is not an outage…
    switch.poll_after(MINUTE).await;
    assert_eq!(switch.console.logins(), 2);
    assert_eq!(switch.reachable().await, json!(true));
    assert!(switch.open_alerts().await.is_empty());
    // …but it is not left at that for another five minutes either.
    switch.poll_after(MINUTE).await;
    assert_eq!(switch.console.logins(), 3);
    assert_eq!(switch.reachable().await, json!(false));
    let alerts = switch.open_alerts().await;
    assert_eq!(alerts.len(), 1, "{alerts:#?}");
    assert_eq!(alerts[0]["severity"], json!("critical"));
    assert_eq!(switch.view().await["down"], json!(true));

    // Down is a verdict too: it stands until somebody asks again, and that
    // is at the usual pace, not once a minute. So does the reason for it,
    // which is what whoever comes to look needs first.
    let down = switch.view().await;
    let reason = down["sources"]["cli"]["error"].clone();
    assert!(reason.is_string(), "{down:#}");
    assert_eq!(down["state"]["last_error"], reason);
    for _ in 1..5 {
        switch.poll_after(MINUTE).await;
        assert_eq!(switch.reachable().await, json!(false));
        let later = switch.view().await;
        assert_eq!(later["sources"], down["sources"]);
        assert_eq!(later["state"]["last_error"], reason);
    }
    assert_eq!(switch.console.logins(), 3);
    assert_eq!(switch.seen(), [1.0, 0.0, 0.0]);

    switch.console.refuse(false);
    switch.poll_after(MINUTE).await;
    assert_eq!(switch.reachable().await, json!(true));
    assert!(switch.open_alerts().await.is_empty(), "and it is over");
}

/// "SNMP" is ticked, and nobody has switched the agent on: it is silent at
/// every poll, also in the minute in which a login finds the switch well.
#[tokio::test]
async fn an_agent_that_never_answers_says_nothing_about_a_device_that_is_logged_in_to() {
    let switch = Switch::new().await;
    switch
        .rpc(
            "devices.update",
            json!({"id": switch.id, "monitor": {"enabled": true, "icmp": false, "snmp": true,
                                                "interval_s": 60}}),
        )
        .await;
    switch.poll().await;
    for _ in 1..20 {
        switch.poll_after(MINUTE).await;
        assert_eq!(switch.reachable().await, json!(true));
        let view = switch.view().await;
        assert_eq!(view["sources"]["snmp"]["ok"], json!(false), "{view:#}");
    }
    assert_eq!(switch.console.logins(), 4, "every five minutes");
    assert_eq!(switch.seen(), [1.0; 4]);
    assert_eq!(switch.alerts().await, 0, "nobody was woken");

    // Gone for good, it is called down as soon as one without the tick.
    switch.console.refuse(true);
    switch.poll_after(MINUTE).await;
    assert!(switch.open_alerts().await.is_empty());
    switch.poll_after(MINUTE).await;
    assert_eq!(switch.open_alerts().await.len(), 1);
    assert_eq!(switch.seen(), [1.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
}

#[tokio::test]
async fn why_a_login_failed_is_said_until_the_next_one_although_echoes_are_answered_in_between() {
    let switch = Switch::new().await;
    switch
        .rpc(
            "devices.update",
            json!({"id": switch.id, "monitor": {"enabled": true, "icmp": true, "snmp": false,
                                                "interval_s": 60}}),
        )
        .await;
    switch.console.refuse(true);
    switch.poll().await;
    let failed = switch.view().await["sources"]["cli"].clone();
    assert_eq!(failed["ok"], json!(false), "{failed:#}");
    assert!(failed["error"].is_string(), "{failed:#}");

    for _ in 1..5 {
        switch.poll_after(MINUTE).await;
        let view = switch.view().await;
        assert_eq!(view["sources"]["icmp"]["ok"], json!(true), "it was asked");
        assert_eq!(view["sources"]["cli"], failed, "and nobody logged in");
    }
    assert_eq!(switch.console.logins(), 1);

    switch.console.refuse(false);
    switch.poll_after(MINUTE).await;
    let view = switch.view().await;
    assert_eq!(view["sources"]["cli"]["ok"], json!(true), "{view:#}");
    assert!(view["sources"]["cli"]["error"].is_null(), "{view:#}");
}

#[tokio::test]
async fn a_login_that_failed_once_is_tried_again_before_anybody_is_woken() {
    let switch = Switch::new().await;
    switch.poll().await;
    switch.console.refuse(true);
    switch.poll_after(5 * MINUTE).await;
    switch.console.refuse(false);
    switch.poll_after(MINUTE).await;
    assert_eq!(switch.console.logins(), 3);
    assert_eq!(switch.seen(), [1.0, 0.0, 1.0]);
    assert_eq!(switch.record().failures, 0);
    assert_eq!(switch.alerts().await, 0);
    // And then it is every five minutes again.
    for _ in 1..5 {
        switch.poll_after(MINUTE).await;
    }
    assert_eq!(switch.console.logins(), 3);
}

#[tokio::test]
async fn somebody_who_asks_for_a_poll_is_not_told_that_nothing_was_due() {
    let switch = Switch::new().await;
    switch.poll().await;
    switch.clock.advance(MINUTE);
    let started = switch
        .rpc("monitor.poll_now", json!({"device_ids": [switch.id]}))
        .await;
    let result = loop {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let job = switch
            .rpc("jobs.get", json!({"id": started["job_id"]}))
            .await;
        if job["state"] != "running" {
            break job["result"].clone();
        }
    };
    assert_eq!(
        result,
        json!({"polled": 1, "up": 1, "down": 0, "unknown": 0, "failed": 0})
    );
    assert_eq!(switch.console.logins(), 2, "it was asked");
}
