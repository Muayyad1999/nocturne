//! `GET /api/events`: the application's event bus over a WebSocket.
//!
//! Each text frame is one event, `{"topic", "payload", "at"}`. The server
//! never expects anything from the client except proof of life: it pings on
//! a fixed interval and drops a client that stays silent for too long.
//!
//! A page in a browser sees no pings, so it cannot tell a quiet stream from a
//! dead one. One that asks for it (`?heartbeat=1`) also gets a small text
//! frame whenever nothing else was sent for a while, and at once when it sends
//! the word `heartbeat`.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::rejection::QueryRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocketUpgrade, close_code};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use futures::{Sink, SinkExt, Stream, StreamExt};
use nocturne_suite::Event;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Notify;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::envelope::ApiError;
use crate::options::Timing;
use crate::pulse::Pulse;
use crate::state::Shared;
use crate::text::printable;

/// The topic of the notice sent when events were dropped for a slow client.
const LAGGED_TOPIC: &str = "events.lagged";

/// The topic of the frame that says the stream is alive.
const HEARTBEAT_TOPIC: &str = "events.heartbeat";

/// What a client sends to have a heartbeat now instead of at the next interval.
const HEARTBEAT_ASKED: &str = "heartbeat";

/// An event larger than this is announced before it is sent. A page sees a
/// frame only once all of it has arrived, and over a slow line (a kilobyte in a
/// second) a large one would pass for silence.
const ANNOUNCED_BYTES: usize = 4 * 1024;

/// Clients have next to nothing to say on this socket; anything bigger is not ours.
const MAX_CLIENT_MESSAGE_BYTES: usize = 64 * 1024;

/// A timer later than this was held up, and the silence it measured proves nothing.
const LATE: Duration = Duration::from_secs(1);

/// How long the closing handshake may take before the socket is simply dropped.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
pub(crate) struct EventsQuery {
    topics: Option<String>,
    heartbeat: Option<String>,
}

/// Whether the client asked for heartbeats. Only a client that did gets them:
/// a script that reads one frame and takes it for the event it asked for must
/// not be handed something else.
fn wants_heartbeat(value: Option<&str>) -> Result<bool, ApiError> {
    match value {
        None | Some("0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(other) => Err(ApiError::invalid(format!(
            "`heartbeat={}` is not understood: use `heartbeat=1` to be sent a sign of life when \
             nothing else happens, or leave it out",
            printable(other, 64)
        ))),
    }
}

/// The upgrade handler. Authentication has already happened in middleware.
pub(crate) async fn connect(
    State(state): State<Shared>,
    query: Result<Query<EventsQuery>, QueryRejection>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let wanted = match query {
        Ok(Query(query)) => TopicFilter::parse(query.topics.as_deref())
            .and_then(|filter| Ok((filter, wants_heartbeat(query.heartbeat.as_deref())?))),
        Err(rejection) => Err(ApiError::invalid(format!(
            "the query string of the event stream address is not valid: {}",
            rejection.body_text()
        ))),
    };
    let (filter, heartbeat) = match wanted {
        Ok(wanted) => wanted,
        Err(refusal) => return refusal.into_response(),
    };
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(rejection) => {
            return ApiError::invalid_with(
                rejection.status(),
                format!(
                    "/api/events is a WebSocket endpoint: connect to it with a WebSocket client \
                     (ws:// or wss://). {}",
                    rejection.body_text()
                ),
            )
            .into_response();
        }
    };
    if state.shutdown.is_cancelled() {
        return ApiError::unavailable("the server is shutting down").into_response();
    }
    if !state.pulse.beats() {
        // A stream opened now would say "connected" and carry nothing.
        return ApiError::unavailable(format!(
            "the engine has not answered for {} s, so there are no events to send; the server's \
             log says more",
            state.pulse.patience().as_secs()
        ))
        .into_response();
    }
    let Ok(slot) = state.event_streams.clone().try_acquire_owned() else {
        return ApiError::unavailable(
            "too many event streams are open on this server; close unused Nocturne tabs",
        )
        .into_response();
    };

    // Subscribed before the handshake is answered: nothing published after
    // the client sees the connection open can be missed.
    let events = state.app.subscribe();
    let in_flight = state.in_flight.enter();
    let timing = state.timing;
    let pulse = heartbeat.then(|| state.pulse.clone());
    let shutdown = state.shutdown.clone();
    upgrade
        .max_message_size(MAX_CLIENT_MESSAGE_BYTES)
        .max_frame_size(MAX_CLIENT_MESSAGE_BYTES)
        .on_failed_upgrade(|err| tracing::debug!(%err, "event stream upgrade failed"))
        .on_upgrade(move |socket| async move {
            let _slot = slot;
            let _in_flight = in_flight;
            run(socket, events, filter, timing, pulse, shutdown).await;
        })
}

/// Which topics a client asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TopicFilter {
    /// `None` is everything.
    patterns: Option<Vec<Pattern>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pattern {
    Exact(String),
    Prefix(String),
}

impl TopicFilter {
    /// Parse the `topics` query value: a comma list in which a trailing `*`
    /// matches a prefix. Absent or blank is everything.
    pub(crate) fn parse(topics: Option<&str>) -> Result<TopicFilter, ApiError> {
        let patterns = topics
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|pattern| !pattern.is_empty())
            .map(|pattern| match pattern.split_once('*') {
                None => Ok(Pattern::Exact(pattern.to_string())),
                Some((prefix, "")) => Ok(Pattern::Prefix(prefix.to_string())),
                Some(_) => Err(ApiError::invalid(format!(
                    "the topic filter `{}` is not understood: `*` may only be the last character \
                     (`devices.*`)",
                    printable(pattern, 64)
                ))),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(TopicFilter {
            patterns: (!patterns.is_empty()).then_some(patterns),
        })
    }

    pub(crate) fn matches(&self, topic: &str) -> bool {
        let Some(patterns) = &self.patterns else {
            return true;
        };
        patterns.iter().any(|pattern| match pattern {
            Pattern::Exact(exact) => topic == exact,
            Pattern::Prefix(prefix) => topic.starts_with(prefix.as_str()),
        })
    }
}

/// Why a session is over.
#[derive(Debug)]
enum Ended {
    /// The server is shutting down.
    Shutdown,
    /// The client said nothing for the idle timeout.
    Silent,
    /// The client closed the stream.
    ClosedByPeer,
    /// The connection is gone.
    Lost,
}

/// Serve one event stream until it ends, then close the socket. With a
/// `pulse`, the client is sent heartbeats for as long as it beats.
pub(crate) async fn run<S, E>(
    socket: S,
    mut events: broadcast::Receiver<Event>,
    filter: TopicFilter,
    timing: Timing,
    pulse: Option<Arc<Pulse>>,
    shutdown: CancellationToken,
) where
    S: Stream<Item = Result<Message, E>> + Sink<Message>,
{
    let (mut sink, mut stream) = socket.split();
    // Holds one question at most, so a client that keeps asking queues nothing.
    let asked = Notify::new();
    let mut heart = pulse.as_deref().map(|pulse| Heart {
        pulse,
        asked: &asked,
        interval: timing.heartbeat_interval,
        // The first frame goes out at once: until it has one, a page does not
        // know that it may expect any.
        due: Instant::now(),
    });
    // Reading and writing are independent futures polled side by side, so a
    // client that stopped reading (writes block) is still timed out, and one
    // that only reads slowly keeps getting credit for its pongs.
    let ended = tokio::select! {
        biased;
        _ = shutdown.cancelled() => Ended::Shutdown,
        ended = watch_peer(&mut stream, timing.ws_idle_timeout, &asked) => ended,
        ended = forward(&mut sink, &mut events, &filter, timing.ws_ping_interval, heart.as_mut()) => ended,
    };

    let farewell = match ended {
        Ended::Lost => return,
        // The reply to the peer's close frame is already queued; `close` flushes it.
        Ended::ClosedByPeer => None,
        Ended::Shutdown => Some(CloseFrame {
            code: close_code::AWAY,
            reason: "the server is shutting down".into(),
        }),
        Ended::Silent => Some(CloseFrame {
            code: close_code::POLICY,
            reason: format!(
                "no traffic from the client for {} s",
                timing.ws_idle_timeout.as_secs()
            )
            .into(),
        }),
    };
    let closing = async {
        match farewell {
            None => {
                let _ = sink.close().await;
            }
            Some(frame) => {
                if sink.send(Message::Close(Some(frame))).await.is_ok() {
                    // Give the peer the chance to answer, so both ends see a clean close.
                    while let Some(Ok(message)) = stream.next().await {
                        if matches!(message, Message::Close(_)) {
                            break;
                        }
                    }
                }
            }
        }
    };
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, closing).await;
}

/// Read from the client until it closes, disappears or stays silent too long.
async fn watch_peer<R, E>(stream: &mut R, idle_timeout: Duration, asked: &Notify) -> Ended
where
    R: Stream<Item = Result<Message, E>> + Unpin,
{
    loop {
        let listening_since = Instant::now();
        match tokio::time::timeout(idle_timeout, stream.next()).await {
            // This computer slept, or was too busy to listen: what the client
            // said meanwhile may be waiting right here, and one on the same
            // computer slept as well. On Windows the clock goes on in a sleep,
            // and without this every page would flicker to offline at each wake.
            Err(_) if listening_since.elapsed() >= idle_timeout + LATE => {}
            Err(_) => return Ended::Silent,
            Ok(None | Some(Err(_))) => return Ended::Lost,
            Ok(Some(Ok(Message::Close(_)))) => return Ended::ClosedByPeer,
            Ok(Some(Ok(Message::Text(text)))) if text.as_str() == HEARTBEAT_ASKED => {
                asked.notify_one();
            }
            // Pongs, pings and anything else: the client is alive.
            Ok(Some(Ok(_))) => {}
        }
    }
}

/// When the next heartbeat of one stream goes out, and whether it may.
struct Heart<'a> {
    pulse: &'a Pulse,
    asked: &'a Notify,
    interval: Duration,
    due: Instant,
}

impl Heart<'_> {
    /// Resolves when a heartbeat is due: nothing was sent for the interval, or
    /// the client asked.
    async fn due(&self) {
        tokio::select! {
            _ = tokio::time::sleep_until(self.due) => {}
            _ = self.asked.notified() => {}
        }
    }

    fn postpone(&mut self) {
        self.due = Instant::now() + self.interval;
    }

    /// The engine does not answer, so nothing may be said now. Looked at again
    /// sooner than after a whole interval: a computer that wakes from sleep
    /// finds the last answer old and has the next one a moment later, and a
    /// page that asked meanwhile waits no longer than an interval.
    fn hold_back(&mut self) {
        self.due = Instant::now() + self.interval / 5;
    }

    /// The frame. It carries the interval, so that no client needs a number of
    /// its own, and the size of a large event that follows right behind it.
    fn frame(&self, next_bytes: Option<usize>) -> Message {
        let mut payload = json!({"interval_ms": self.interval.as_millis() as u64});
        if let Some(bytes) = next_bytes {
            payload["next_bytes"] = json!(bytes);
        }
        Message::Text(
            json!({"topic": HEARTBEAT_TOPIC, "payload": payload, "at": now_ms()})
                .to_string()
                .into(),
        )
    }
}

/// Write events, heartbeats and pings to the client until the socket fails.
async fn forward<W>(
    sink: &mut W,
    events: &mut broadcast::Receiver<Event>,
    filter: &TopicFilter,
    ping_interval: Duration,
    mut heart: Option<&mut Heart<'_>>,
) -> Ended
where
    W: Sink<Message> + Unpin,
{
    let mut ping = tokio::time::interval_at(Instant::now() + ping_interval, ping_interval);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let frame = tokio::select! {
            _ = ping.tick() => Message::Ping(Default::default()),
            // In the loop that takes events off the bus, not in a task beside
            // it: a heartbeat says that whoever would bring an alert is at work.
            _ = async {
                match &heart {
                    Some(heart) => heart.due().await,
                    None => std::future::pending().await,
                }
            } => match &mut heart {
                Some(heart) if heart.pulse.beats() => heart.frame(None),
                // The engine does not answer. Silence is how the page finds out.
                Some(heart) => {
                    heart.hold_back();
                    continue;
                }
                None => continue,
            },
            received = events.recv() => match received {
                Ok(event) if filter.matches(&event.topic) => match serde_json::to_string(&event) {
                    Ok(text) => Message::Text(text.into()),
                    Err(err) => {
                        tracing::error!(topic = %event.topic, %err, "an event could not be encoded");
                        continue;
                    }
                },
                Ok(_) => continue,
                // The client fell behind and the bus dropped events for it.
                // Which ones is unknown, so it is told regardless of its filter.
                Err(RecvError::Lagged(missed)) => Message::Text(lagged_notice(missed).into()),
                // Cannot happen while the application is alive; nothing more will come.
                Err(RecvError::Closed) => return Ended::Shutdown,
            },
        };
        let text_bytes = match &frame {
            Message::Text(text) => text.len(),
            _ => 0,
        };
        if let Some(heart) = &heart
            && text_bytes > ANNOUNCED_BYTES
            && sink.send(heart.frame(Some(text_bytes))).await.is_err()
        {
            return Ended::Lost;
        }
        if sink.send(frame).await.is_err() {
            return Ended::Lost;
        }
        // A page sees no pings, so only a text frame counts as a sign of life.
        if let Some(heart) = &mut heart
            && text_bytes > 0
        {
            heart.postpone();
        }
    }
}

fn lagged_notice(missed: u64) -> String {
    json!({"topic": LAGGED_TOPIC, "payload": {"missed": missed}, "at": now_ms()}).to_string()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::mpsc;
    use serde_json::Value;
    use std::pin::Pin;
    use std::task::{Context, Poll};
    use tokio::task::JoinHandle;

    /// The server's end of an in-memory socket.
    struct ServerEnd {
        from_client: mpsc::UnboundedReceiver<Message>,
        to_client: mpsc::Sender<Message>,
    }

    impl Stream for ServerEnd {
        type Item = Result<Message, std::convert::Infallible>;

        fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
            Pin::new(&mut self.from_client)
                .poll_next(cx)
                .map(|item| item.map(Ok))
        }
    }

    impl Sink<Message> for ServerEnd {
        type Error = mpsc::SendError;

        fn poll_ready(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<Result<(), Self::Error>> {
            Pin::new(&mut self.to_client).poll_ready(cx)
        }

        fn start_send(mut self: Pin<&mut Self>, item: Message) -> Result<(), Self::Error> {
            Pin::new(&mut self.to_client).start_send(item)
        }

        fn poll_flush(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<Result<(), Self::Error>> {
            Pin::new(&mut self.to_client).poll_flush(cx)
        }

        fn poll_close(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<Result<(), Self::Error>> {
            Pin::new(&mut self.to_client).poll_close(cx)
        }
    }

    /// A running session and the client's view of it.
    struct Session {
        bus: broadcast::Sender<Event>,
        send: mpsc::UnboundedSender<Message>,
        receive: mpsc::Receiver<Message>,
        shutdown: CancellationToken,
        task: JoinHandle<()>,
        started: Instant,
    }

    impl Session {
        /// `backlog` is how many frames the client's side buffers; beyond it the server's writes block.
        fn start(topics: Option<&str>, bus_capacity: usize, backlog: usize) -> Session {
            Session::start_with(topics, bus_capacity, backlog, None)
        }

        /// A session of a client that asked for heartbeats, from an engine that
        /// stays alive unless the test holds on to its pulse and says otherwise.
        fn beating(topics: Option<&str>) -> Session {
            let pulse = Arc::new(Pulse::new(Duration::from_secs(1_000_000)));
            Session::start_with(topics, 64, 64, Some(pulse))
        }

        fn start_with(
            topics: Option<&str>,
            bus_capacity: usize,
            backlog: usize,
            pulse: Option<Arc<Pulse>>,
        ) -> Session {
            let (bus, events) = broadcast::channel(bus_capacity);
            let (send, from_client) = mpsc::unbounded();
            let (to_client, receive) = mpsc::channel(backlog);
            let shutdown = CancellationToken::new();
            let task = tokio::spawn(run(
                ServerEnd {
                    from_client,
                    to_client,
                },
                events,
                TopicFilter::parse(topics).unwrap(),
                Timing::default(),
                pulse,
                shutdown.clone(),
            ));
            Session {
                bus,
                send,
                receive,
                shutdown,
                task,
                started: Instant::now(),
            }
        }

        fn publish(&self, topic: &str, payload: Value, at: i64) {
            self.bus
                .send(Event {
                    topic: topic.to_string(),
                    payload,
                    at,
                })
                .unwrap();
        }

        async fn frame(&mut self) -> Option<Message> {
            self.receive.next().await
        }

        async fn json(&mut self) -> Value {
            match self.frame().await {
                Some(Message::Text(text)) => serde_json::from_str(&text).unwrap(),
                other => panic!("expected a text frame, got {other:?}"),
            }
        }

        /// The next text frame as JSON. Pings are answered on the way.
        async fn beyond_pings(&mut self) -> Value {
            loop {
                match self.frame().await {
                    Some(Message::Ping(_)) => self.pong(),
                    Some(Message::Text(text)) => return serde_json::from_str(&text).unwrap(),
                    other => panic!("expected a text frame, got {other:?}"),
                }
            }
        }

        async fn heartbeat(&mut self) -> Value {
            let frame = self.beyond_pings().await;
            assert_eq!(frame["topic"], "events.heartbeat", "{frame}");
            frame["payload"].clone()
        }

        fn ask(&self) {
            self.send
                .unbounded_send(Message::Text("heartbeat".into()))
                .unwrap();
        }

        fn seconds(&self) -> u64 {
            self.started.elapsed().as_secs()
        }

        fn pong(&self) {
            self.send
                .unbounded_send(Message::Pong(Default::default()))
                .unwrap();
        }
    }

    async fn ended(task: JoinHandle<()>) {
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the session ends")
            .unwrap();
    }

    #[test]
    fn topic_filters() {
        let all = TopicFilter::parse(None).unwrap();
        assert!(all.matches("devices.changed") && all.matches("anything"));
        for blank in ["", " ", ",", " , ,"] {
            assert_eq!(TopicFilter::parse(Some(blank)).unwrap(), all, "{blank:?}");
        }

        let some = TopicFilter::parse(Some("devices.*, alerts.raised,terminal.data.*")).unwrap();
        for topic in [
            "devices.changed",
            "devices.state",
            "devices.",
            "alerts.raised",
            "terminal.data.abc",
        ] {
            assert!(some.matches(topic), "{topic}");
        }
        for topic in [
            "devices",
            "device.changed",
            "alerts.raised.again",
            "alerts.cleared",
            "audit.appended",
            "terminal.data",
            "",
        ] {
            assert!(!some.matches(topic), "{topic}");
        }

        let star = TopicFilter::parse(Some("*")).unwrap();
        assert!(star.matches("anything.at.all") && star.matches(""));
        let prefix = TopicFilter::parse(Some("dev*")).unwrap();
        assert!(prefix.matches("devices.changed") && !prefix.matches("alerts.dev"));

        for bad in ["a.*.c", "*.changed", "a**", "ok,b*d"] {
            assert!(TopicFilter::parse(Some(bad)).is_err(), "{bad}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn events_are_forwarded_in_order_as_json() {
        let mut session = Session::start(None, 16, 16);
        session.publish(
            "devices.changed",
            json!({"ids": ["a"], "change": "created"}),
            1_700_000_000_123,
        );
        session.publish("audit.appended", json!(null), 5);
        assert_eq!(
            session.json().await,
            json!({"topic": "devices.changed", "payload": {"ids": ["a"], "change": "created"}, "at": 1_700_000_000_123_i64})
        );
        assert_eq!(
            session.json().await,
            json!({"topic": "audit.appended", "payload": null, "at": 5})
        );
    }

    #[tokio::test(start_paused = true)]
    async fn only_matching_topics_are_forwarded() {
        let mut session = Session::start(Some("devices.*"), 16, 16);
        session.publish("audit.appended", json!(1), 1);
        session.publish("devices.changed", json!(2), 2);
        session.publish("alerts.raised", json!(3), 3);
        session.publish("devices.state", json!(4), 4);
        assert_eq!(session.json().await["payload"], 2);
        assert_eq!(session.json().await["payload"], 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_fell_behind_is_told_how_much_it_missed() {
        // The bus keeps 4 events; 10 are published before the session gets to run.
        let mut session = Session::start(Some("seq"), 4, 16);
        for n in 0..10 {
            session.publish("seq", json!(n), n);
        }
        let notice = session.json().await;
        assert_eq!(notice["topic"], "events.lagged");
        assert_eq!(notice["payload"], json!({"missed": 6}));
        let at = notice["at"].as_i64().unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        assert!((now - 60_000..=now).contains(&at), "at = {at}, now = {now}");
        for n in 6..10 {
            assert_eq!(
                session.json().await,
                json!({"topic": "seq", "payload": n, "at": n})
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_lag_notice_is_sent_even_when_the_filter_matches_nothing() {
        let mut session = Session::start(Some("nothing.matches"), 2, 16);
        for n in 0..5 {
            session.publish("seq", json!(n), n);
        }
        let notice = session.json().await;
        assert_eq!(notice["topic"], "events.lagged");
        assert_eq!(notice["payload"]["missed"], 3);
    }

    #[tokio::test(start_paused = true)]
    async fn the_server_pings_every_20_seconds_and_keeps_a_client_that_answers() {
        let mut session = Session::start(None, 16, 16);
        for round in 1..=10 {
            assert_eq!(
                session.frame().await,
                Some(Message::Ping(Default::default()))
            );
            assert_eq!(session.seconds(), 20 * round);
            session.pong();
        }
        assert!(!session.task.is_finished());
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_silent_for_60_seconds_is_dropped() {
        let mut session = Session::start(None, 16, 16);
        assert_eq!(
            session.frame().await,
            Some(Message::Ping(Default::default()))
        );
        assert_eq!(session.seconds(), 20);
        assert_eq!(
            session.frame().await,
            Some(Message::Ping(Default::default()))
        );
        assert_eq!(session.seconds(), 40);
        match session.frame().await {
            Some(Message::Close(Some(frame))) => {
                assert_eq!(frame.code, 1008);
                assert!(frame.reason.contains("60 s"), "{}", frame.reason);
            }
            other => panic!("expected a close frame, got {other:?}"),
        }
        assert_eq!(session.seconds(), 60);
        ended(session.task).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_is_not_dropped_for_the_time_the_server_itself_slept() {
        let mut session = Session::start(None, 64, 64);
        tokio::time::sleep(Duration::from_secs(5)).await;
        // Eight hours go by at once: no timer fired meanwhile, and all are late.
        tokio::time::advance(Duration::from_secs(8 * 3600)).await;
        assert_eq!(
            session.frame().await,
            Some(Message::Ping(Default::default())),
            "it is asked first"
        );
        session.pong();
        tokio::time::sleep(Duration::from_secs(50)).await;
        assert!(!session.task.is_finished());

        // One that says nothing afterwards either is dropped as ever.
        let silent_since = session.started.elapsed() - Duration::from_secs(50);
        loop {
            match session.frame().await {
                Some(Message::Ping(_)) => {}
                Some(Message::Close(Some(frame))) => break assert_eq!(frame.code, 1008),
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(
            session.started.elapsed() - silent_since,
            Duration::from_secs(60)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn any_frame_from_the_client_restarts_the_idle_clock() {
        let mut session = Session::start(None, 16, 16);
        tokio::time::sleep(Duration::from_secs(50)).await;
        session
            .send
            .unbounded_send(Message::Text("still here".into()))
            .unwrap();
        // Pings at 20, 40, 60, 80 and 100 s, then the drop 60 s after the last sign of life.
        let mut pings = 0;
        loop {
            match session.frame().await {
                Some(Message::Ping(_)) => pings += 1,
                Some(Message::Close(_)) => break,
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(pings, 5);
        assert_eq!(session.seconds(), 110);
        ended(session.task).await;
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_closes_the_stream_with_going_away() {
        let mut session = Session::start(None, 16, 16);
        session.publish("a", json!(1), 1);
        assert_eq!(session.json().await["topic"], "a");

        session.shutdown.cancel();
        match session.frame().await {
            Some(Message::Close(Some(frame))) => assert_eq!(frame.code, 1001),
            other => panic!("expected a close frame, got {other:?}"),
        }
        // The client answers the close; the session ends without waiting out its timeout.
        session.send.unbounded_send(Message::Close(None)).unwrap();
        ended(session.task).await;
        assert_eq!(session.started.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_does_not_wait_long_for_a_client_that_never_answers() {
        let mut session = Session::start(None, 16, 16);
        session.shutdown.cancel();
        assert!(matches!(session.frame().await, Some(Message::Close(_))));
        ended(session.task).await;
        assert_eq!(session.started.elapsed(), CLOSE_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_close_from_the_client_ends_the_session() {
        let session = Session::start(None, 16, 16);
        session.send.unbounded_send(Message::Close(None)).unwrap();
        ended(session.task).await;
        assert_eq!(session.started.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn a_vanished_client_ends_the_session() {
        let session = Session::start(None, 16, 16);
        drop(session.send);
        ended(session.task).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_stopped_reading_is_still_dropped_and_shut_down() {
        // No buffer on the client side: the server's writes block forever.
        let silent = Session::start(None, 64, 0);
        for n in 0..10 {
            silent.publish("seq", json!(n), n);
        }
        tokio::time::sleep(Duration::from_secs(59)).await;
        assert!(!silent.task.is_finished(), "not silent for long enough yet");
        ended(silent.task).await;
        // The idle timeout, then one attempt to say goodbye into the blocked socket.
        assert_eq!(
            silent.started.elapsed(),
            Duration::from_secs(60) + CLOSE_TIMEOUT
        );

        let stuck = Session::start(None, 64, 0);
        for n in 0..10 {
            stuck.publish("seq", json!(n), n);
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        stuck.shutdown.cancel();
        ended(stuck.task).await;
        assert_eq!(
            stuck.started.elapsed(),
            Duration::from_secs(5) + CLOSE_TIMEOUT
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_stream_says_every_5_seconds_that_it_is_alive_and_how_often_it_will() {
        // The filter matches nothing: what is part of the transport is not filtered.
        let mut session = Session::beating(Some("nothing.matches"));
        for round in 0..10 {
            assert_eq!(session.heartbeat().await, json!({"interval_ms": 5000}));
            assert_eq!(
                session.seconds(),
                5 * round,
                "the first at once, then on time"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_heartbeat_has_the_shape_of_every_other_frame() {
        let mut session = Session::beating(None);
        let frame = session.beyond_pings().await;
        let mut fields: Vec<&str> = frame
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(fields, ["at", "payload", "topic"]);
        let at = frame["at"].as_i64().unwrap();
        assert!((now_ms() - 60_000..=now_ms()).contains(&at), "{at}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_did_not_ask_for_heartbeats_never_gets_one() {
        let mut session = Session::start(None, 16, 64);
        session.ask();
        for _ in 0..10 {
            assert_eq!(
                session.frame().await,
                Some(Message::Ping(Default::default()))
            );
            session.pong();
        }
        assert_eq!(session.seconds(), 200);
    }

    #[tokio::test(start_paused = true)]
    async fn an_event_is_sign_of_life_enough_and_one_that_was_filtered_away_is_none() {
        let mut session = Session::beating(Some("seen"));
        session.heartbeat().await;

        tokio::time::sleep(Duration::from_secs(3)).await;
        session.publish("seen", json!(1), 1);
        assert_eq!(session.beyond_pings().await["topic"], "seen");
        assert_eq!(session.seconds(), 3);
        session.heartbeat().await;
        assert_eq!(session.seconds(), 8, "5 s after the event, not at 5 s");

        tokio::time::sleep(Duration::from_secs(3)).await;
        session.publish("not.seen", json!(2), 2);
        session.heartbeat().await;
        assert_eq!(session.seconds(), 13, "the page saw nothing at 11 s");
    }

    #[tokio::test(start_paused = true)]
    async fn a_ping_does_not_put_the_heartbeat_off() {
        let mut session = Session::beating(None);
        let mut beats = Vec::new();
        while session.seconds() < 60 {
            session.heartbeat().await;
            beats.push(session.seconds());
        }
        assert_eq!(beats, (0..=12).map(|n| n * 5).collect::<Vec<u64>>());
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_asks_is_answered_at_once_and_not_once_for_each_question() {
        let mut session = Session::beating(None);
        session.heartbeat().await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        for _ in 0..1_000 {
            session.ask();
        }
        session.heartbeat().await;
        assert_eq!(session.seconds(), 2);
        // All thousand were on the table before the first was looked at.
        let mut answers = 1;
        loop {
            session.heartbeat().await;
            if session.seconds() > 2 {
                break;
            }
            answers += 1;
        }
        assert!(answers <= 2, "{answers} answers");
        assert_eq!(session.seconds(), 7);

        session
            .send
            .unbounded_send(Message::Text("something else".into()))
            .unwrap();
        session.heartbeat().await;
        assert_eq!(session.seconds(), 12, "other words are still ignored");
    }

    #[tokio::test(start_paused = true)]
    async fn an_engine_that_does_not_answer_makes_the_stream_silent_until_it_does() {
        let pulse = Arc::new(Pulse::new(Duration::from_secs(30)));
        let mut session = Session::start_with(None, 64, 64, Some(pulse.clone()));
        let mut last = 0;
        // Nobody marks the pulse: the engine is stuck from the start.
        let silent = loop {
            match tokio::time::timeout(Duration::from_secs(60), session.frame()).await {
                Ok(Some(Message::Ping(_))) => session.pong(),
                Ok(Some(Message::Text(_))) => last = session.seconds(),
                other => panic!("unexpected {other:?}"),
            }
            if session.seconds() >= 100 {
                break session.seconds();
            }
        };
        assert_eq!(last, 25, "the last heartbeat before the 30 s were over");
        session.ask();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(
            session.receive.try_recv().is_err(),
            "asking does not help either"
        );
        assert!(silent >= 100 && !session.task.is_finished());

        pulse.answered();
        session.heartbeat().await;
        assert!(session.seconds() <= silent + 6, "{}", session.seconds());
    }

    #[tokio::test(start_paused = true)]
    async fn a_question_put_just_before_the_engine_answers_again_is_not_lost() {
        // A computer that wakes from sleep: the last answer is old, the page
        // asks at once and waits 5 s, and the engine answers a moment later.
        let pulse = Arc::new(Pulse::new(Duration::from_secs(3)));
        let mut session = Session::start_with(None, 64, 64, Some(pulse.clone()));
        session.heartbeat().await;
        tokio::time::sleep(Duration::from_millis(5_500)).await;
        session.ask();
        tokio::time::sleep(Duration::from_millis(100)).await;
        pulse.answered();
        let answer = tokio::time::timeout(Duration::from_millis(1_100), session.heartbeat()).await;
        assert!(answer.is_ok(), "the page has taken the stream for dead");
    }

    #[tokio::test(start_paused = true)]
    async fn a_large_event_is_announced_with_its_size() {
        let mut session = Session::beating(None);
        session.heartbeat().await;
        session.publish("small", json!("x".repeat(1_000)), 1);
        session.publish("large", json!("x".repeat(200_000)), 2);
        assert_eq!(session.beyond_pings().await["topic"], "small");
        let announced = session.heartbeat().await;
        let Some(Message::Text(large)) = session.frame().await else {
            panic!("the event follows its announcement");
        };
        assert_eq!(
            announced,
            json!({"interval_ms": 5000, "next_bytes": large.len()})
        );

        let mut plain = Session::start(None, 16, 16);
        plain.publish("large", json!("x".repeat(200_000)), 2);
        assert_eq!(plain.json().await["topic"], "large");
    }

    #[test]
    fn whether_heartbeats_are_wanted() {
        for (value, wanted) in [
            (None, false),
            (Some("0"), false),
            (Some("false"), false),
            (Some("1"), true),
            (Some("true"), true),
        ] {
            assert_eq!(wants_heartbeat(value).unwrap(), wanted, "{value:?}");
        }
        for bad in ["", "yes", "5"] {
            assert!(wants_heartbeat(Some(bad)).is_err(), "{bad:?}");
        }
    }
}
