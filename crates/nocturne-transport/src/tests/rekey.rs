//! Key re-exchanges in the middle of traffic.
//!
//! russh lets the side that starts a re-exchange take, before the other
//! side's KEXINIT arrives, at most twice its configured window of channel
//! messages; beyond that it ends the session ("Pending buffer limit
//! reached"). What the other side may have in flight is up to a window per
//! channel, so several busy channels can pass that limit. These tests put
//! that much in flight on purpose, with a [`valve`] holding one direction
//! back while the re-exchange starts; and they hold the client to renewing
//! its keys before they have carried their limit, however many channels are
//! open.

use std::sync::Arc;
use std::time::Duration;

use super::support::{Lab, Tap, Valve, pattern, soon, tap, valve};
use crate::serve::{SshServerOptions, serve_ssh_over};
use crate::ssh::RekeyPolicy;
use crate::{AcceptAnyHostKey, Connection, SshParams, SshSession};

/// Long enough for a key exchange that was going to start to have started.
const SETTLE: Duration = Duration::from_millis(500);
/// The window of a client channel (russh's default, which ours keeps).
const CLIENT_WINDOW: usize = 2 * 1024 * 1024;
/// The window of a `serve_ssh` channel.
const SERVER_WINDOW: usize = 256 * 1024;

/// Our client and our server, joined by a [`valve`].
async fn joined_by_a_valve(
    rekey: Option<RekeyPolicy>,
    server: SshServerOptions,
) -> (SshSession, Arc<Lab>, Valve) {
    let (near, far, valve) = valve();
    let lab = Lab::new();
    tokio::spawn(serve_ssh_over(far, lab.clone(), server));
    let params = SshParams {
        host: "pipe".to_owned(),
        username: "op".to_owned(),
        ..SshParams::default()
    };
    let session = soon(SshSession::connect_over_with(
        near,
        &params,
        Arc::new(AcceptAnyHostKey),
        rekey,
    ))
    .await
    .unwrap();
    (session, lab, valve)
}

async fn shells(session: &SshSession, count: usize) -> Vec<Tap<Connection>> {
    let mut shells = Vec::new();
    for _ in 0..count {
        let mut shell = tap(soon(session.shell()).await.unwrap());
        shell.until(b"lab> ").await;
        shells.push(shell);
    }
    shells
}

/// Re-keys after `bytes` either way once it is safe to, never on time
/// alone, and with no limit to what one set of keys carries.
fn after_bytes(bytes: usize) -> Option<RekeyPolicy> {
    limited(bytes, u64::MAX)
}

/// [`after_bytes`], and at once after `at_most` either way.
fn limited(bytes: usize, at_most: u64) -> Option<RekeyPolicy> {
    Some(RekeyPolicy {
        every_bytes: bytes as u64,
        every: None,
        at_most_bytes: at_most,
    })
}

/// Has each shell's device print `bytes` of [`pattern`], and lets the
/// server put all of it on the way while nothing reaches the client.
/// Returns the command that was typed.
async fn output_in_flight(shells: &[Tap<Connection>], valve: &Valve, bytes: usize) -> String {
    valve.to_client.hold();
    let command = format!("flood {bytes} 32000\r");
    for shell in shells {
        shell.send(command.clone()).await.unwrap();
    }
    valve.to_client.wait_queued(shells.len() * bytes).await;
    command
}

/// Reads what [`output_in_flight`] put on the way, checking every byte.
async fn output_arrives(shells: &mut [Tap<Connection>], command: &str, bytes: usize) {
    for (index, shell) in shells.iter_mut().enumerate() {
        shell.until(command.as_bytes()).await;
        let printed = shell.exactly(bytes).await;
        for (at, byte) in printed.iter().enumerate() {
            assert_eq!(*byte, pattern(at), "shell {index}: byte {at} is wrong");
        }
        shell.until(b"\r\nlab> ").await;
    }
}

/// Asks the device something, after ending whatever line was typed so far.
async fn still_answers(shell: &mut Tap<Connection>) {
    shell.send("\rsize\r").await.unwrap();
    shell.until(b"120x40\r\nlab> ").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_exchange_that_falls_due_while_shells_have_output_in_flight_does_not_end_the_session()
{
    // Four shells each have most of a window of output on the way when the
    // client is due for new keys: about four times what russh takes in
    // during a re-exchange it starts itself.
    const FLOOD: usize = CLIENT_WINDOW - 16 * 1024;
    const DUE_AFTER: usize = 256 * 1024;
    let (session, lab, valve) =
        joined_by_a_valve(after_bytes(DUE_AFTER), SshServerOptions::default()).await;
    let mut shells = shells(&session, 4).await;
    let before = session.key_exchanges();
    let command = output_in_flight(&shells, &valve, FLOOD).await;

    // Input that takes the client past its threshold.
    let typed = vec![b'.'; DUE_AFTER];
    shells[0].send(typed.clone()).await.unwrap();
    tokio::time::sleep(SETTLE).await;
    valve.to_client.release();

    output_arrives(&mut shells, &command, FLOOD).await;
    assert_eq!(shells[0].exactly(DUE_AFTER).await, typed);
    for shell in &mut shells {
        still_answers(shell).await;
    }
    assert_eq!(
        session.key_exchanges(),
        before,
        "keys were exchanged while four shells were open"
    );

    // With one shell left, nothing can be in flight that russh would not
    // take: the overdue exchange happens now.
    let mut last = shells.pop().unwrap();
    for shell in shells {
        shell.close().await;
    }
    let rekeyed = async {
        while session.key_exchanges() == before {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    soon(rekeyed).await;
    still_answers(&mut last).await;
    last.close().await;
    soon(session.close()).await;
    lab.wait_idle().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn output_still_on_its_way_on_closed_shells_holds_a_key_exchange_back() {
    // Three shells with a window of output on the way; two are closed,
    // which leaves a single channel open — but the server only stops
    // sending on the others once our CLOSE has reached it, and what it sent
    // before is still on the way: three windows, half again what russh
    // takes.
    const FLOOD: usize = CLIENT_WINDOW - 16 * 1024;
    const DUE_AFTER: usize = 128 * 1024;
    let (session, lab, valve) =
        joined_by_a_valve(after_bytes(DUE_AFTER), SshServerOptions::default()).await;
    let mut shells = shells(&session, 3).await;
    let command = output_in_flight(&shells, &valve, FLOOD).await;
    let exchanges = session.key_exchanges();
    for _ in 0..2 {
        shells.remove(0).close().await;
    }
    let typed = vec![b'.'; DUE_AFTER];
    shells[0].send(typed.clone()).await.unwrap();
    tokio::time::sleep(SETTLE).await;
    valve.to_client.release();

    output_arrives(&mut shells, &command, FLOOD).await;
    assert_eq!(shells[0].exactly(DUE_AFTER).await, typed);
    let rekeyed = async {
        while session.key_exchanges() == exchanges {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    soon(rekeyed).await;
    still_answers(&mut shells[0]).await;
    shells.pop().unwrap().close().await;
    soon(session.close()).await;
    lab.wait_idle().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_with_one_shell_re_keys_on_schedule_under_load_and_loses_nothing() {
    const DUE_AFTER: usize = 512 * 1024;
    const FLOOD: usize = 8 * 1024 * 1024;
    let (session, lab, _valve) =
        joined_by_a_valve(after_bytes(DUE_AFTER), SshServerOptions::default()).await;
    let mut shells = shells(&session, 1).await;
    let before = session.key_exchanges();
    let command = format!("flood {FLOOD} 32000\r");
    shells[0].send(command.clone()).await.unwrap();
    output_arrives(&mut shells, &command, FLOOD).await;
    // Output keeps coming while an exchange is under way (up to a window
    // of it), so each one takes more than DUE_AFTER to come round again.
    let exchanges = session.key_exchanges() - before;
    assert!(
        exchanges >= 2,
        "{exchanges} key exchanges for {FLOOD} bytes"
    );
    still_answers(&mut shells[0]).await;
    shells.pop().unwrap().close().await;
    soon(session.close()).await;
    lab.wait_idle().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn keys_are_renewed_before_they_carry_their_limit_however_many_shells_stay_open() {
    // A second shell stays open throughout, so the scheduled exchange never
    // finds a moment with one channel; and our server starts one only at its
    // own limit, a gibibyte. Without a limit on the client's side the whole
    // flood, and anything after it, would pass under one key.
    const DUE_AFTER: usize = 64 * 1024;
    const AT_MOST: u64 = 1024 * 1024;
    const FLOOD: usize = 8 * 1024 * 1024;
    let (session, lab, _valve) =
        joined_by_a_valve(limited(DUE_AFTER, AT_MOST), SshServerOptions::default()).await;
    let mut shells = shells(&session, 2).await;
    let before = session.key_exchanges();
    let command = format!("flood {FLOOD} 32000\r");
    shells[0].send(command.clone()).await.unwrap();
    output_arrives(&mut shells[..1], &command, FLOOD).await;
    // Each exchange comes at most a limit and a window (output keeps coming
    // until the server has the request) after the one before.
    let exchanges = session.key_exchanges() - before;
    assert!(
        exchanges >= 2,
        "{exchanges} key exchanges for {FLOOD} bytes with two shells open"
    );
    for shell in &mut shells {
        still_answers(shell).await;
    }
    for shell in shells {
        shell.close().await;
    }
    soon(session.close()).await;
    lab.wait_idle().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_idle_session_re_keys_when_its_time_is_up() {
    let rekey = Some(RekeyPolicy {
        every_bytes: 1 << 30,
        every: Some(Duration::from_millis(300)),
        at_most_bytes: 1 << 30,
    });
    let (session, lab, _valve) = joined_by_a_valve(rekey, SshServerOptions::default()).await;
    let mut shells = shells(&session, 1).await;
    let before = session.key_exchanges();
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert!(
        session.key_exchanges() > before,
        "no key exchange in a second"
    );
    still_answers(&mut shells[0]).await;
    shells.pop().unwrap().close().await;
    soon(session.close()).await;
    lab.wait_idle().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_that_russh_ends_during_a_key_exchange_says_so() {
    // Forced: a key exchange started while four windows of output are on
    // the way, as the client itself does only when its keys reach their
    // limit while several channels are busy.
    const FLOOD: usize = CLIENT_WINDOW - 16 * 1024;
    let (session, _lab, valve) = joined_by_a_valve(None, SshServerOptions::default()).await;
    let mut shells = shells(&session, 4).await;
    output_in_flight(&shells, &valve, FLOOD).await;
    session.start_key_exchange().await;
    tokio::time::sleep(SETTLE).await;
    valve.to_client.release();

    for shell in &mut shells {
        let (_, reason) = shell.until_closed().await;
        let reason = reason.unwrap_or_default();
        assert!(
            reason.contains("key re-exchange") && reason.contains("in flight"),
            "{reason}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn russh_ends_the_connection_of_a_server_that_starts_a_key_exchange_with_input_in_flight() {
    // Why `serve_ssh` starts a key exchange only at the key limit: made to
    // start one here, once it has read a window's worth, with four shells'
    // windows of input on the way — twice what russh lets it take before the
    // client answers. If this stops failing, russh has lifted that limit and
    // the server could re-key earlier (docs/dev/spec-transport.md, "Key
    // re-exchanges").
    let server = SshServerOptions {
        rekey_limits: Some(russh::Limits::new(
            1 << 30,
            SERVER_WINDOW,
            Duration::from_secs(3600),
        )),
        ..SshServerOptions::default()
    };
    let (session, _lab, valve) = joined_by_a_valve(None, server).await;
    let mut shells = shells(&session, 4).await;
    valve.to_server.hold();
    let typed: Vec<u8> = (0..SERVER_WINDOW).map(pattern).collect();
    for shell in &shells {
        shell.send(typed.clone()).await.unwrap();
    }
    valve
        .to_server
        .wait_queued(shells.len() * SERVER_WINDOW)
        .await;
    valve.to_server.release();

    for shell in &mut shells {
        let (_, reason) = shell.until_closed().await;
        assert_eq!(
            reason.as_deref(),
            Some("connection closed by remote host"),
            "russh no longer ends such a connection"
        );
    }
}

/// A server that never answers a request to open a channel.
struct Mute(Vec<russh::server::ChannelOpenHandle>);

impl russh::server::Handler for Mute {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<russh::server::Auth, Self::Error> {
        Ok(russh::server::Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _channel: russh::Channel<russh::server::Msg>,
        reply: russh::server::ChannelOpenHandle,
        _session: &mut russh::server::Session,
    ) -> Result<(), Self::Error> {
        self.0.push(reply);
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_channel_given_up_on_before_the_server_answered_holds_scheduled_key_exchanges_back() {
    // The server may still open it, and send on it, uncounted. (Keys that
    // reach their limit are renewed all the same; nothing here comes near.)
    let (near, far) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let key = russh::keys::PrivateKey::random(
            &mut russh::keys::key::safe_rng(),
            russh::keys::Algorithm::Ed25519,
        )
        .unwrap();
        let config = Arc::new(russh::server::Config {
            methods: russh::MethodSet::from(&[russh::MethodKind::None][..]),
            keys: vec![key],
            ..russh::server::Config::default()
        });
        if let Ok(session) = russh::server::run_stream(config, far, Mute(Vec::new())).await {
            let _ = session.await;
        }
    });
    let rekey = Some(RekeyPolicy {
        every_bytes: 1 << 30,
        every: Some(Duration::from_millis(200)),
        at_most_bytes: 1 << 30,
    });
    let params = SshParams {
        host: "pipe".to_owned(),
        username: "op".to_owned(),
        ..SshParams::default()
    };
    let session = soon(SshSession::connect_over_with(
        near,
        &params,
        Arc::new(AcceptAnyHostKey),
        rekey,
    ))
    .await
    .unwrap();
    let rekeyed = async {
        while session.key_exchanges() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    soon(rekeyed).await;

    let error = session
        .exec("true", Duration::from_millis(300))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "timeout", "{error}");
    // One that was under way may still complete; none starts after it.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let given_up = session.key_exchanges();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(session.key_exchanges(), given_up);
}

/// A server that opens channels, never answers a request made on them, and
/// says which of them the client closed.
struct Unanswering(tokio::sync::mpsc::UnboundedSender<russh::ChannelId>);

impl russh::server::Handler for Unanswering {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<russh::server::Auth, Self::Error> {
        Ok(russh::server::Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _channel: russh::Channel<russh::server::Msg>,
        reply: russh::server::ChannelOpenHandle,
        _session: &mut russh::server::Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn channel_close(
        &mut self,
        channel: russh::ChannelId,
        _session: &mut russh::server::Session,
    ) -> Result<(), Self::Error> {
        let _ = self.0.send(channel);
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_shell_given_up_on_after_its_channel_opened_has_the_channel_closed() {
    // Left open, the channel would no longer be counted while the server
    // could still send on it; and it would stay open on the server for good.
    let (near, far) = tokio::io::duplex(64 * 1024);
    let (closes, mut closed) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let key = russh::keys::PrivateKey::random(
            &mut russh::keys::key::safe_rng(),
            russh::keys::Algorithm::Ed25519,
        )
        .unwrap();
        let config = Arc::new(russh::server::Config {
            methods: russh::MethodSet::from(&[russh::MethodKind::None][..]),
            keys: vec![key],
            ..russh::server::Config::default()
        });
        if let Ok(session) = russh::server::run_stream(config, far, Unanswering(closes)).await {
            let _ = session.await;
        }
    });
    let params = SshParams {
        host: "pipe".to_owned(),
        username: "op".to_owned(),
        connect_timeout_ms: 1000,
        ..SshParams::default()
    };
    let session = soon(SshSession::connect_over_with(
        near,
        &params,
        Arc::new(AcceptAnyHostKey),
        None,
    ))
    .await
    .unwrap();

    // The server never answers the request for a terminal.
    let error = soon(session.shell()).await.unwrap_err();
    assert_eq!(error.code(), "timeout", "{error}");
    let channel = tokio::time::timeout(Duration::from_secs(5), closed.recv()).await;
    assert!(
        matches!(channel, Ok(Some(_))),
        "the server never heard the channel closed"
    );
}
