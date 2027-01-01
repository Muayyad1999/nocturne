//! One call, carried out once, however often the browser sends it.
//!
//! A browser keeps connections for later calls. When one of them breaks under
//! a call before any of the answer has come, Chromium takes it for a
//! connection that had gone stale and sends the request again over a new one,
//! a `POST` like any other. It does not know that the server has long been
//! working on it, and tells nobody, the page least of all. A change would then
//! be applied twice and a payment booked twice. So the page gives each call
//! that may change something a name of its own, and a name that comes again is
//! handed the answer of the first.
//!
//! An answer may hold a secret: a password just made, a configuration that
//! somebody asked to see in clear. So none outlasts the locking of the vault,
//! and those of the methods that are there to hand one out are not kept at all.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::envelope::ApiError;
use crate::text::printable;

/// The header that names a call.
pub(crate) const CALL_HEADER: &str = "x-nocturne-call";

const MAX_ID_CHARS: usize = 64;

/// How long an answer is kept after the call has ended. A browser waiting on a
/// connection that died asks it for a sign of life every 45 s and gives up
/// after ten of those, which is the longest it can take to send again.
const KEEP: Duration = Duration::from_secs(15 * 60);

/// How much of them is kept in all. Beyond it the oldest go, and only the
/// names stay: then a repeated call is refused instead of answered.
const MAX_KEPT_BYTES: usize = 32 * 1024 * 1024;

/// How many names are kept, of keys typed into terminals and of everything else
/// each: a busy quarter of an hour of typing in many windows.
const MAX_CALLS: usize = 50_000;

/// Keys typed into a terminal. They are calls like any other, and a thousand
/// times as many, so their names are kept apart: typing must not push out the
/// name of a payment. They are kept as long, too, because a browser that
/// waits on a dead connection for minutes would send the keys again by then,
/// and a device would take them.
const KEYS: [&str; 2] = ["terminal.input", "terminal.input_many"];

/// The methods whose answer may be a secret, each by its full name: a password
/// or a key, a configuration in clear, what a device printed. Whoever waits for
/// one gets it, and then it is gone from here. So is every answer that was
/// asked for with [`redact: false`](asks_for_clear_text), whatever the method.
/// (The page gives a read no name, `ui/src/api/requestLimits.ts`; a script may.)
const SECRET_ANSWERS: &[&str] = &[
    // The secret answers begin here.
    "ansible.export_playbook",
    "config.export",
    "design.export",
    "design.generate",
    "devices.exec",
    "labs.export",
    "labs.node.config",
    "labs.node.config_set",
    "places.secret.show",
    "playbooks.run_get",
    "runner.compare",
    "runner.export",
    "runner.get",
    "runner.search",
    "sftp.read_text",
    "templates.render",
    "terminal.snapshot",
    "terminal.snippets.export",
    "terminal.snippets.render",
    "tools.base64",
    "tools.keys.generate",
    "tools.password",
    "tools.secret.decode",
    "tools.secret.encode",
    "tools.secret.identify",
    // The secret answers end here.
];

/// Whether the caller wants to see what is hidden otherwise. One name for it is
/// used all over the application, and what comes back is not for keeping.
fn asks_for_clear_text(params: &Value) -> bool {
    match params {
        Value::Object(fields) => fields.iter().any(|(name, value)| {
            (name == "redact" && *value == false) || asks_for_clear_text(value)
        }),
        Value::Array(items) => items.iter().any(asks_for_clear_text),
        _ => false,
    }
}

/// How often what is too old is looked for.
const TIDY: Duration = Duration::from_secs(60);

/// An answer that can be given more than once.
#[derive(Clone, Debug)]
pub(crate) struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl Answer {
    pub(crate) async fn of(response: Response) -> Answer {
        let (head, body) = response.into_parts();
        match axum::body::to_bytes(body, usize::MAX).await {
            Ok(body) => Answer {
                status: head.status,
                headers: head.headers,
                body,
            },
            // Cannot happen with a body that is in memory already.
            Err(err) => {
                Box::pin(Answer::of(
                    ApiError::internal(format!("the answer could not be read: {err}"))
                        .into_response(),
                ))
                .await
            }
        }
    }
}

impl IntoResponse for Answer {
    fn into_response(self) -> Response {
        (self.status, self.headers, self.body).into_response()
    }
}

#[derive(Clone, Debug)]
enum Outcome {
    Running,
    Answered(Answer),
    /// The call was carried out; its answer is not kept (any more).
    Forgotten,
}

fn forgotten() -> watch::Receiver<Outcome> {
    watch::channel(Outcome::Forgotten).1
}

struct Call {
    /// What was asked, so that a name used for two different calls is an error
    /// and not somebody else's answer.
    asked: [u8; 32],
    outcome: watch::Receiver<Outcome>,
    /// When it ended, and how large its answer was.
    ended: Option<(Instant, usize)>,
}

/// The calls that carried a name, those of the last quarter of an hour.
#[derive(Clone, Default)]
pub(crate) struct Calls {
    keys: Book,
    others: Book,
}

#[derive(Clone, Default)]
struct Book {
    known: Arc<std::sync::Mutex<Known>>,
}

#[derive(Default)]
struct Known {
    calls: HashMap<String, Call>,
    /// The size of all the answers in `calls`.
    bytes: usize,
    tidied: Option<Instant>,
    /// How often all answers had to go. One that was begun before the last time
    /// and ends after it is not kept either.
    purges: u64,
}

/// What a call with a name turned out to be.
pub(crate) enum Begun {
    /// The first of its name: carry it out, and [`finish`](Ticket::finish) it.
    New(Ticket, Waiting),
    /// Sent before.
    Again(Waiting),
}

/// The duty to carry a call out. Dropped without [`finish`](Ticket::finish), it
/// ends the call without an answer.
pub(crate) struct Ticket {
    book: Book,
    id: String,
    outcome: watch::Sender<Outcome>,
    /// Whether the answer may be kept for whoever comes later.
    keep: bool,
    purges: u64,
    is_over: bool,
}

/// The answer to come.
pub(crate) struct Waiting(watch::Receiver<Outcome>);

/// The name in the request's headers, if it has one.
pub(crate) fn call_id(headers: &HeaderMap) -> Result<Option<&str>, ApiError> {
    let Some(value) = headers.get(CALL_HEADER) else {
        return Ok(None);
    };
    let text = value.to_str().unwrap_or("");
    let is_fine = (1..=MAX_ID_CHARS).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if is_fine {
        Ok(Some(text))
    } else {
        Err(ApiError::invalid(format!(
            "the header `{CALL_HEADER}: {}` is not understood: give every call a new name of up \
             to {MAX_ID_CHARS} letters, digits, `-` and `_`, or leave it out",
            printable(text, 80)
        )))
    }
}

impl Calls {
    /// Take on the call `id` of `method` with `params`; `asked` is the whole
    /// request body.
    pub(crate) fn begin(
        &self,
        method: &str,
        params: &Value,
        id: &str,
        asked: &[u8],
    ) -> Result<Begun, ApiError> {
        let (book, other) = if KEYS.contains(&method) {
            (&self.keys, &self.others)
        } else {
            (&self.others, &self.keys)
        };
        let used = || {
            ApiError::invalid(format!(
                "the call name `{id}` has been used for another call already: give every call a \
                 new one"
            ))
        };
        if other.lock().calls.contains_key(id) {
            return Err(used());
        }
        let asked: [u8; 32] = Sha256::digest(asked).into();
        let mut known = book.lock();
        if let Some(call) = known.calls.get(id) {
            if call.asked != asked {
                return Err(used());
            }
            return Ok(Begun::Again(Waiting(call.outcome.clone())));
        }
        let (sender, receiver) = watch::channel(Outcome::Running);
        known.calls.insert(
            id.to_owned(),
            Call {
                asked,
                outcome: receiver.clone(),
                ended: None,
            },
        );
        Ok(Begun::New(
            Ticket {
                book: book.clone(),
                id: id.to_owned(),
                outcome: sender,
                keep: !SECRET_ANSWERS.contains(&method) && !asks_for_clear_text(params),
                purges: known.purges,
                is_over: false,
            },
            Waiting(receiver),
        ))
    }

    /// Let go of every answer there is, and of those of the calls under way as
    /// soon as they have been given. The names stay: nothing is carried out
    /// twice for it.
    pub(crate) fn forget_answers(&self) {
        for book in [&self.keys, &self.others] {
            let mut known = book.lock();
            known.purges += 1;
            known.bytes = 0;
            for call in known.calls.values_mut() {
                if let Some((_, size)) = &mut call.ended {
                    *size = 0;
                    call.outcome = forgotten();
                }
            }
        }
    }
}

impl Book {
    fn lock(&self) -> std::sync::MutexGuard<'_, Known> {
        // Nothing in here can leave the map half changed.
        self.known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Let go of what is too old or too much. Calls still running stay.
    fn tidy(&self) {
        let mut known = self.lock();
        let is_over = |known: &Known| known.bytes > MAX_KEPT_BYTES || known.calls.len() > MAX_CALLS;
        // Not for every key typed into a terminal.
        if !is_over(&known) && known.tidied.is_some_and(|at| at.elapsed() < TIDY) {
            return;
        }
        known.tidied = Some(Instant::now());
        // The oldest first; a tenth more than must be, so that a busy server
        // does not do this for every call.
        let most_calls = if known.calls.len() > MAX_CALLS {
            MAX_CALLS / 10 * 9
        } else {
            MAX_CALLS
        };
        let most_bytes = if known.bytes > MAX_KEPT_BYTES {
            MAX_KEPT_BYTES / 10 * 9
        } else {
            MAX_KEPT_BYTES
        };
        let mut ended: Vec<(Instant, String)> = known
            .calls
            .iter()
            .filter_map(|(id, call)| call.ended.map(|(at, _)| (at, id.clone())))
            .collect();
        ended.sort_by_key(|(at, _)| *at);
        for (at, id) in &ended {
            if at.elapsed() >= KEEP || known.calls.len() > most_calls {
                if let Some(call) = known.calls.remove(id) {
                    known.bytes -= call.ended.map_or(0, |(_, size)| size);
                }
            } else if known.bytes > most_bytes {
                let Some(call) = known.calls.get_mut(id) else {
                    continue;
                };
                let size = call.ended.replace((*at, 0)).map_or(0, |(_, size)| size);
                call.outcome = forgotten();
                known.bytes -= size;
            } else {
                break;
            }
        }
    }
}

impl Ticket {
    /// The call has ended with `answer`.
    pub(crate) fn finish(mut self, answer: Answer) {
        self.end(Some(answer));
    }

    fn end(&mut self, answer: Option<Answer>) {
        self.is_over = true;
        let size = answer.as_ref().map_or(0, |answer| answer.body.len());
        let is_answered = answer.is_some();
        // Whoever waits holds on to this channel, whatever the book says later.
        if let Some(answer) = answer {
            self.outcome.send_replace(Outcome::Answered(answer));
        }
        {
            let mut known = self.book.lock();
            let known = &mut *known;
            let keep = self.keep && known.purges == self.purges;
            if let Some(call) = known.calls.get_mut(&self.id) {
                if is_answered && !keep {
                    call.outcome = forgotten();
                }
                let size = if keep { size } else { 0 };
                call.ended = Some((Instant::now(), size));
                known.bytes += size;
            }
        }
        self.book.tidy();
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        // The task that had it panicked. Its name must not stay for ever.
        if !self.is_over {
            self.end(None);
        }
    }
}

impl Waiting {
    /// The answer, as soon as there is one.
    pub(crate) async fn answer(mut self) -> Response {
        let ended = self
            .0
            .wait_for(|outcome| !matches!(outcome, Outcome::Running))
            .await
            .map(|outcome| outcome.clone());
        match ended {
            Ok(Outcome::Answered(answer)) => answer.into_response(),
            Ok(Outcome::Forgotten) => ApiError::outcome_unknown(
                "this call was sent twice by the browser and carried out once; its answer is not \
                 kept any more. Look at what it changed, or ask again if it was a question",
            )
            .into_response(),
            Ok(Outcome::Running) | Err(_) => ApiError::internal(
                "the call ended without an answer; this is a bug, and the server log has the \
                 details",
            )
            .into_response(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope;
    use serde_json::json;

    async fn answer(text: &str) -> Answer {
        Answer::of(envelope::success(json!(text))).await
    }

    fn begin(calls: &Calls, id: &str) -> Begun {
        calls
            .begin("devices.create", &Value::Null, id, b"body")
            .unwrap()
    }

    async fn read(waiting: Waiting) -> Value {
        let body = axum::body::to_bytes(waiting.answer().await.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    fn first(begun: Begun) -> (Ticket, Waiting) {
        match begun {
            Begun::New(ticket, waiting) => (ticket, waiting),
            Begun::Again(_) => panic!("taken for a repetition"),
        }
    }

    fn again(begun: Begun) -> Waiting {
        match begun {
            Begun::New(..) => panic!("it would be carried out twice"),
            Begun::Again(waiting) => waiting,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_repeated_call_gets_the_first_ones_answer_during_and_after_it() {
        let calls = Calls::default();
        let (ticket, waiting) = first(begin(&calls, "a"));
        let during = again(begin(&calls, "a"));
        ticket.finish(answer("done").await);
        for waiting in [waiting, during, again(begin(&calls, "a"))] {
            assert_eq!(read(waiting).await, json!({"ok": true, "result": "done"}));
        }
        first(begin(&calls, "b"));
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_kept_for_a_quarter_of_an_hour_and_a_running_call_for_as_long_as_it_runs()
    {
        let calls = Calls::default();
        let (slow, _) = first(begin(&calls, "slow"));
        first(begin(&calls, "quick")).0.finish(answer("1").await);
        tokio::time::advance(KEEP - Duration::from_secs(1)).await;
        calls.others.tidy();
        again(begin(&calls, "quick"));
        tokio::time::advance(Duration::from_secs(3600)).await;
        calls.others.tidy();
        assert_eq!(calls.others.lock().calls.len(), 1, "the quick one is gone");
        again(begin(&calls, "slow"));
        slow.finish(answer("2").await);
    }

    #[tokio::test(start_paused = true)]
    async fn answers_too_large_to_keep_leave_a_name_that_is_refused_and_not_carried_out_again() {
        let calls = Calls::default();
        let large = "x".repeat(MAX_KEPT_BYTES / 2 + 1);
        for id in ["old", "new"] {
            first(begin(&calls, id)).0.finish(answer(&large).await);
            tokio::time::advance(Duration::from_secs(1)).await;
        }
        assert_eq!(
            read(again(begin(&calls, "old"))).await["error"]["code"],
            "timeout"
        );
        assert_eq!(read(again(begin(&calls, "new"))).await["ok"], true);
    }

    #[tokio::test(start_paused = true)]
    async fn a_store_of_answers_that_is_full_is_not_gone_through_for_every_call() {
        let calls = Calls::default();
        let body = answer(&"x".repeat(MAX_KEPT_BYTES / 100)).await;
        let mut times_tidied = 0;
        for n in 0..200 {
            tokio::time::advance(Duration::from_millis(1)).await;
            let before = calls.others.lock().tidied;
            first(begin(&calls, &n.to_string())).0.finish(body.clone());
            let known = calls.others.lock();
            assert!(known.bytes <= MAX_KEPT_BYTES);
            times_tidied += usize::from(known.tidied != before);
        }
        assert!(times_tidied < 20, "{times_tidied}");
        assert_eq!(read(again(begin(&calls, "199"))).await["ok"], true);
        assert_eq!(
            read(again(begin(&calls, "0"))).await["error"]["code"],
            "timeout"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_flood_of_calls_pushes_the_oldest_out_and_none_that_still_runs() {
        let calls = Calls::default();
        let (running, _) = first(begin(&calls, "running"));
        let small = answer("1").await;
        for n in 0..=MAX_CALLS {
            if n == 1 {
                tokio::time::advance(Duration::from_secs(1)).await;
            }
            first(begin(&calls, &n.to_string())).0.finish(small.clone());
        }
        assert!(calls.others.lock().calls.len() <= MAX_CALLS);
        again(begin(&calls, "running"));
        again(begin(&calls, &MAX_CALLS.to_string()));
        first(begin(&calls, "0"));
        running.finish(small);
    }

    #[tokio::test]
    async fn a_name_used_for_another_call_is_an_error_and_not_somebody_elses_answer() {
        let calls = Calls::default();
        let _running = first(calls.begin("x.save", &Value::Null, "a", b"one").unwrap());
        assert!(calls.begin("x.save", &Value::Null, "a", b"two").is_err());
        // Nor across the two books.
        assert!(
            calls
                .begin("terminal.input", &Value::Null, "a", b"one")
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_call_that_ends_without_an_answer_says_so() {
        let calls = Calls::default();
        let (ticket, waiting) = first(begin(&calls, "a"));
        drop(ticket);
        assert_eq!(read(waiting).await["error"]["code"], "internal");
        assert_eq!(
            read(again(begin(&calls, "a"))).await["error"]["code"],
            "internal",
            "and is not carried out again"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_name_of_a_call_that_panicked_goes_with_the_others() {
        let calls = Calls::default();
        drop(first(begin(&calls, "a")).0);
        tokio::time::advance(KEEP).await;
        calls.others.tidy();
        assert!(calls.others.lock().calls.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn no_answer_outlasts_the_locking_of_the_vault_and_every_name_does() {
        let calls = Calls::default();
        first(begin(&calls, "ended")).0.finish(answer("1").await);
        let (running, waiting) = first(begin(&calls, "running"));

        calls.forget_answers();
        running.finish(answer("2").await);
        assert_eq!(read(waiting).await["result"], "2", "who waits gets it");
        for id in ["ended", "running"] {
            let code = read(again(begin(&calls, id))).await["error"]["code"].clone();
            assert_eq!(code, "timeout", "{id}");
        }
        assert_eq!(calls.others.lock().bytes, 0);

        // What is begun afterwards is kept as ever.
        first(begin(&calls, "later")).0.finish(answer("3").await);
        assert_eq!(read(again(begin(&calls, "later"))).await["result"], "3");
    }

    #[tokio::test(start_paused = true)]
    async fn a_secret_is_given_to_whoever_waits_for_it_and_kept_for_nobody() {
        let in_clear = json!({"items": [{"id": "r1", "redact": false}]});
        for (method, params) in [("tools.password", &json!({})), ("x.show", &in_clear)] {
            is_kept_for_nobody(method, params).await;
        }

        let calls = Calls::default();
        let ask = || {
            calls
                .begin("x.show", &json!({"redact": true}), "a", b"body")
                .unwrap()
        };
        first(ask()).0.finish(answer("******").await);
        assert_eq!(read(again(ask())).await["result"], "******");
    }

    async fn is_kept_for_nobody(method: &str, params: &Value) {
        let calls = Calls::default();
        let ask = || calls.begin(method, params, "a", b"body").unwrap();
        let (ticket, waiting) = first(ask());
        let during = again(ask());
        ticket.finish(answer("hunter2").await);
        for waiting in [waiting, during] {
            assert_eq!(read(waiting).await["result"], "hunter2");
        }
        // And not `conflict`, which a screen would show as "nothing was done".
        let repeated = read(again(ask())).await;
        assert_eq!(repeated["error"]["code"], "timeout");
        assert_eq!(repeated["error"]["details"], json!({"outcome": "unknown"}));
        assert_eq!(calls.others.lock().bytes, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn busy_typing_does_not_push_out_the_name_of_a_payment() {
        let calls = Calls::default();
        let small = answer("1").await;
        first(begin(&calls, "payment")).0.finish(small.clone());
        tokio::time::advance(Duration::from_secs(1)).await;
        for n in 0..=MAX_CALLS {
            first(
                calls
                    .begin("terminal.input", &Value::Null, &format!("k{n}"), b"x")
                    .unwrap(),
            )
            .0
            .finish(small.clone());
        }
        again(begin(&calls, "payment"));
        assert!(calls.keys.lock().calls.len() <= MAX_CALLS);
    }

    #[test]
    fn names() {
        let mut headers = HeaderMap::new();
        assert_eq!(call_id(&headers).unwrap(), None);
        for (name, fine) in [
            ("0f3a-B_9", true),
            (&*"a".repeat(64), true),
            (&*"a".repeat(65), false),
            ("", false),
            ("a b", false),
            ("a\u{e9}", false),
        ] {
            headers.insert(
                CALL_HEADER,
                axum::http::HeaderValue::from_bytes(name.as_bytes()).unwrap(),
            );
            assert_eq!(call_id(&headers).is_ok(), fine, "{name:?}");
        }
    }
}
