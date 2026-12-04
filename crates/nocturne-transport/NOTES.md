# nocturne-transport — working notes

Running log so the work can be resumed after an interruption.
Spec: `docs/dev/spec-transport.md`.

## How to build

Real workspace loads again (coordinator restored the sibling stubs):

```
cd /home/user/nocturne && CARGO_TARGET_DIR=/home/user/.cache/nocturne-target/transport cargo <cmd> -p nocturne-transport
```

ALWAYS scope with `-p nocturne-transport` (also `cargo fmt -p nocturne-transport`, never a bare `cargo fmt`).
Fallback only if another crate's manifest breaks the workspace again (mention in report): shadow workspace at
`/tmp/claude-0/-home-user-netops-ai/862b16f9-1524-5810-bc17-cca256bcf369/scratchpad/shadow`
(copy of root Cargo.toml with `members = ["crates/nocturne-transport"]`, internal path deps removed,
`crates/nocturne-transport` symlinked, run cargo from that dir with the same CARGO_TARGET_DIR).

## Status

- [x] research russh 0.65.1 / russh-sftp 3.0.1 / serialport 4.10.1 / portable-pty 0.9.0 APIs
- [x] Cargo.toml deps (russh-sftp, serialport no-default-features, portable-pty, socket2)
- [x] connection.rs / error.rs / relay.rs / pump.rs / net.rs  (compiled, 34 unit tests pass)
- [x] ssh/{mod(params),algorithms,keys,auth,client,jump,sftp} written + compiles (`cargo check --tests` ok); NOT yet exercised
- [x] telnet/{mod(client),protocol} written + compiles; NOT yet exercised
- [x] serve/{mod,ssh,telnet} written + compiles; NOT yet exercised
- [x] serial.rs, local.rs written + compile; NOT yet exercised
- [x] in-process SSH tests: src/tests/ssh.rs — 44 pass (login/auth matrix, kbd-int fallback, keys, banner, resize,
      6 MB integrity, close reasons, keepalive timeout, jump 1+2 hops + failures, legacy matrix vs own server,
      slow-reader/keepalive, bulk echo no-deadlock, 24 MiB stalled reader, concurrency). Verified the back-pressure
      tests FAIL when the relay high-water mark is set to 1 (naive pump) → they have teeth.
- [x] in-process telnet / local / serial tests written; whole lib suite = 165 tests, passes 3x in a row (~7 s)
- [x] interop harness tests/common/mod.rs: throwaway user noctest-<pid>, scratch dir /tmp/nocturne-interop-<pid>,
      watchdog `sh` process (own process group) that removes user/daemons/scratch (+ /run/sshd if a run created it and
      no other run is active) once the test binary is gone. SKIPPED notices bypass libtest capture.
- [x] tests/openssh_interop.rs: 22 tests, pass 3x back-to-back, no leftovers. Verified against real sshd 9.6p1:
      password, kbd-int via PAM (password fallback + explicit + wrong), pubkey (ed25519, rsa-sha2-512, ecdsa-384 by
      ssh-keygen, encrypted OpenSSH ed25519, encrypted PEM RSA, key file), banner, MaxAuthTries disconnect message,
      exec (stdout/stderr/status/5 MB/parallel/signal/timeout), SFTP (realpath/mkdir/write/read/stat/upload+progress/
      list+symlinks/download+progress/rename/remove/errors), jump (1 hop, 2 hops, AllowTcpForwarding no), server
      ClientAlive keepalives with a paused reader, killed session, known_hosts; LEGACY: kex group1-sha1/group14-sha1/
      gex-sha1, ciphers aes128/192/256-cbc + 3des-cbc, MACs hmac-sha1(+etm), host keys ssh-rsa + ssh-dss, user sig
      ssh-rsa(SHA-1) + DSA user key; Auto/Always connect+flag, Never => NoCommonAlgorithm naming the algorithm.
      NOT supported by russh (named in error): hmac-md5, hmac-md5-96, hmac-sha1-96, umac-64, umac-128-etm, sntrup761.
- [x] tests/telnetd_interop.rs: 4 tests vs GNU inetutils telnetd 2.5 (test acts as inetd; real /bin/login as the
      throwaway user): TTYPE→$TERM, NAWS + resize→stty size, IAC IAC / CR NUL from server, CR LF = one Enter,
      100k lines volume, IAC BRK interrupts foreground cmd, wrong password "Login incorrect". Pass 3x, no leftovers.
- [x] remove `#![allow(dead_code)]` from lib.rs, clippy clean (--all-targets, also for x86_64-pc-windows-gnu), fmt,
      windows cross-check (`cargo check --target x86_64-pc-windows-gnu -p nocturne-transport` → Finished)
- [x] review pass 2 (after the summary/compaction), found + fixed in serve/* and relay:
      * serve_ssh DEADLOCK under bulk input (reproduced: 24 MB echo, 1 in 6 runs under load): stalling the channel
        reader froze russh's loop, so the client's WINDOW_ADJUSTs for our output sat behind unread input. Fix =
        real flow control: `server::Handler::adjust_window` returns a 2-byte target window while a device is
        behind (`Congestion`), channel read every 10 ms meanwhile; channel is never left unread. Hard cap
        INPUT_LIMIT 8 MiB → channel closed with a stderr notice + exit status 1 (only reachable by clients that
        ignore their window). Server window 256 KiB.
        (Client side cannot do this: russh 0.65.1 *client* ignores the value returned by `adjust_window`.)
      * device output lost when the device stopped taking input while client input was still staged ("deaf"
        device): bridges now keep delivering output and drop the input (both servers).
      * serve_telnet: a client that half-closes (`nc -N`, `printf | nc`) now gets the device's answer; early input
        bounded; zero NAWS/pty sizes ignored (RFC 1073 / RFC 4254) in both servers.
      * Relay: `Staging` usable before the channel exists; non-data items weigh 64 bytes against the high-water mark.
      * in-process suite now 176 tests.
      * JUMP-HOST DEADLOCK (reproduced: 4 shells × 4.8 MB echo through a hop hung 7 runs of 8): inner session
        blocked writing into the tunnel (window used up) while the outer session's loop was blocked handing
        tunnel data to a reader that was not reading → the window adjustment never got processed. Fix =
        `ssh/tunnel.rs`: a task always drains the outer channel into a Relay (cap 32 MiB); inner session reads
        from that. 8/8 pass after; also verified against real sshd as hop (new openssh_interop test: 3 raw `cat`
        shells × 3.2 MB echo + SFTP 6 MiB up/down twice, one session through the hop).
      * Later (Windows CI stall, finding t2): the same wait exists between any two russh session loops at the two
        ends of one connection, client ↔ `serve_ssh` included — russh writes all it has before it reads again, so
        once both have more to send than the socket buffers hold, neither reads. Linux autotunes loopback buffers
        to megabytes and hid it (0 of 75 runs froze, one core and busy loops included); with tcp_wmem/tcp_rmem
        fixed in a private netns: ≥ 448 KiB never, 384 KiB 1/10, 320 KiB 8/10, ≤ 256 KiB 25/25 (both sockets
        with full Recv-Q and Send-Q, nothing moving). With the drain: 0 of 190 runs froze, the same conditions
        down to 4 KiB buffers. `tunnel.rs` became `drain.rs`, applied to
        the transport of every client session (every hop, so the tunnel too) and every `serve_ssh` connection.
        Tests over a 2 KiB in-memory pipe: our client ↔ our server, ↔ a plain russh server, plain russh client ↔
        our server. Not affected: OpenSSH as the peer (it keeps reading while it writes).
- [x] Finding t3 (a key re-exchange under load ends the session, russh `Error::Pending`): russh 0.65.1 lets the
      side that STARTS a re-exchange take at most 2 × its config `window_size` of the other side's messages ≥ 50
      (payload: data + 9/13 header bytes) before that side's KEXINIT, then ends the session; the answering side is
      never limited. Reproduced deterministically with `tests::support::valve` (one direction held while the
      exchange starts): client starting with 4 × 2 MiB of serve_ssh output in flight → `Pending` in our client;
      serve_ssh made to start (test knob `rekey_limits`) with 4 × 256 KiB of input in flight → `Pending` in the
      server, client sees "connection closed by remote host"; 10/10 runs each. OpenSSH: sshd starting (RekeyLimit
      3 s) with 8 MB of our input in flight → fine (queues its replies); our client forced to start with 8 MB of
      sshd output in flight → our `Pending`; `ssh` re-keying every 64 KiB against serve_ssh → fine.
      Fix: serve_ssh starts none (limits `rekey::never()`); the client turns russh's automatic re-keying off and
      runs its own schedule (`ssh/rekey.rs`, 1 GiB / 1 h, legacy volume only) that asks (`rekey_soon`) only while
      ≤ 1 channel is open, and after a channel WE let go of, only after a ping round trip (russh removes a channel
      we close at once and never calls `channel_close` for the server's answering CLOSE, so what the server sent
      on it before our CLOSE reached it is flushed by the ping). Channels are counted by id with a `ChannelLease`,
      let go of only once the channel's CLOSE is queued (`let_go_after`): shell task, exec `Command`, and
      `LeasedStream` for SFTP and jump tunnels — russh's `ChannelStream` sends its CLOSE from a spawned task, and
      russh-sftp drops the stream only when its own tasks end, so neither could order CLOSE before the ping.
      A channel open given up on before the answer, or a CLOSE not queued within 2 s: `lost_track`, the session
      starts no more re-keys.
      `Error::Pending` gets its own close reason. Experiment code (sshd on a scratch port):
      `.../scratchpad/work/fix:transport-rekey/openssh-experiments.rs`.
      Review: that left a session with ≥ 2 channels (or `lost_track`) and a server that never re-keys using
      one key for ever (test: 2 shells, 8 MiB flood, 0 exchanges), and `serve_ssh` never re-keying at all. Now
      `rekey::KEY_LIMIT` = 1 GiB either way (OpenSSH 9.6 `ssh -v`: 3des-cbc and chacha20-poly1305 "rekey out
      after 134217728 blocks", AES 4294967296; RFC 4344 §3.2 advises 1 GB, not 2^(L/4) blocks, for L < 128):
      the client schedules at 512 MiB / 1 h (≤ 1 channel) and asks at once at 1 GiB whatever the channels
      (no ping, no gate); `serve_ssh` limits = 1 GiB payload either way, never on time (`at_key_limit`).
      Also: `shell()`/`sftp()` given up on after the channel opened now close it (`Unfinished`, formerly
      exec's `Command`): a dropped russh `Channel` sends no CLOSE, so the lease was let go of an open channel.
- [x] tests/stock_clients.rs (8 tests): serve_ssh / serve_telnet against the stock OpenSSH `ssh` client
      (no terminal + in a pty via our own `connect_local`: pty size, window-change, password and
      keyboard-interactive via SSH_ASKPASS, every modern kex/cipher/MAC + compression + ed25519/rsa-sha2 host
      keys, 12 MiB of input into a slow device = 33 pause/resume cycles of the flow control, killed client),
      inetutils `telnet` in a pty (NAWS, ECHO/SGA character mode, resize) and `nc -N` pipelines (half-close).
- [ ] IN PROGRESS: rest of the review (serial.rs, connection.rs, keys/algorithms, error), then full re-run of
      everything (lib + openssh_interop + telnetd_interop + stock_clients, clippy --all-targets, fmt --check,
      windows check + windows clippy)
- [ ] final report (SubagentHandback)

### Test plan (in-process, crate-internal `#[cfg(test)]` modules so pub(crate) server options are usable)
SSH: password ok/fail; key auth (ed25519, rsa file, encrypted); kbd-int only server (Password fallback +
KeyboardInteractive + wrong pw); resize; initial size; large output integrity (5 MB); close reasons (device exit →
"exit status 0", local close → None, server shutdown → "disconnected by the server: ...", TCP loss); verifier
accept/reject/TOFU-changed (restart server with new key on same port); banner; exec refused; jump 1 hop + 2 hops,
jump errors (target unreachable, forwarding prohibited, hop auth failure, >5 hops); legacy matrix against own server
(kex g1/g14/gex-sha1, aes-cbc/3des, hmac-sha1, ssh-rsa, ssh-dss) Auto flags / Never NoCommonAlgorithm / Always+modern
not flagged; slow reader + server keepalive (many small chunks, reader paused) survives; bulk echo with late reader
does not deadlock; 20 concurrent sessions; session released after close; two shells on one SshSession.
Telnet: client<->serve_telnet (NAWS size at open, echo, resize, break, exit, close); CR/IAC data both ways;
raw TCP fake with split IAC sequences; no duplicate replies. Local: sh -c printf, interactive, resize (stty size),
env/cwd, exit status, close kills child. Serial: pty pair (unix).

## Design decisions

- Back-pressure: russh delivers channel data with `chan.send().await` *inside its session loop* and
  re-opens the SSH window automatically, so a consumer that stops calling `channel.wait()` freezes the
  whole session (keepalives, other channels, jump hops). Therefore every russh channel reader (client
  shell, server session) drains continuously into a `Relay` (ordered staging queue, coalesces small
  chunks, bounded by a byte high-water mark) which feeds the bounded mpsc. Below the mark the russh
  loop is never blocked; above it we stop draining (TCP back-pressure, nothing dropped).
- Each direction of every transport is an independent task/thread → no duplex deadlock.
- RFC 4335 break: russh 0.65.1 has NO way to send a custom channel request ("break") →
  `Connection::send_break()` on an SSH shell returns `TransportError::Unsupported`; `supports_break()` accessor.
- `ConnectionInfo.server_banner` = SSH identification string, then "\n" + pre-auth banner if any.
- LegacyCrypto: modern set ≈ OpenSSH defaults (incl. ecdh-nistp), legacy adds group14-sha1, gex-sha1,
  group1-sha1, ssh-rsa, ssh-dss, aes*-cbc, 3des-cbc, hmac-sha1(-etm). Auto retries once on NoCommonAlgo
  (or remote DISCONNECT KeyExchangeFailed during kex). SHA-1 RSA *user* signatures also count as legacy
  (Never → NoCommonAlgorithm). Time-based rekey disabled when the legacy set is in use.
- Auth: probe with `none` first to learn server methods; Password → `password` method if offered, else
  keyboard-interactive; kbd-int answers every prompt, stops answering when the same prompt repeats.
- Contract structs (ConnectionInfo, Backend, params) are built literally elsewhere: a new field is added only with
  `#[serde(default)]` and every literal in the workspace updated in the same change, as `local_addr` and
  `peer_addr` were (radio delivery D1, docs/dev/spec-transport.md).
- `ConnectionWriter::close(&self)` returns `()` like `Connection::close`.

## Research findings (russh 0.65.1, read from ~/.cargo/registry/src/*/russh-0.65.1)

Client API facts:
- `client::Handler::check_server_key(&mut self, &PublicKeyOrCertificate) -> Result<bool, Self::Error>`
  (`russh::keys::PublicKeyOrCertificate`, `.public_key()` gives `ssh_key::PublicKey`).
- `client::Handler::kex_done(&mut self, shared_secret, names: &russh::Names, session)` — negotiated
  `names.kex/.key/.cipher/.client_mac/.server_mac`. Called on rekey too. `session.remote_sshid()`.
- `client::Handler::auth_banner(&mut self, banner, session)`; `disconnected(reason: DisconnectReason<E>)`
  with `ReceivedDisconnect(RemoteDisconnectInfo{reason_code,message,lang_tag})` or `Error(E)`; called
  before the channels are dropped (so `channel.wait()==None` ⇒ reason already recorded).
- `client::connect_stream(Arc<Config>, stream, handler) -> Result<Handle<H>, H::Error>`.
  Pre-kex errors are returned from it (`Error::NoCommonAlgo{kind,ours,theirs}`, `UnknownKey`, `Disconnect`...).
- Session ends when Handle + all channel write halves are dropped (no DISCONNECT sent) → send
  `handle.disconnect(ByApplication, ..)` for a clean close.
- kbd-int: while an InfoRequest is pending the session loop only accepts `AuthInfoResponse` → must always respond.
- `GexParams::new(min, preferred, max)` rejects min < 2048 → 1024-bit GEX groups impossible.
- publickey auth always probes first (no signature) then signs. `best_supported_rsa_hash()`:
  `Some(Some(h))`, `Some(None)` (ext-info without rsa-sha2), `None` (no ext-info).
- Re-keying: `Limits::new` asserts ≤ 1 GiB (nonce reuse); the struct literal does not. russh counts payload
  bytes for its limits (reset per key); sequence numbers wrap silently. `client::Handle::rekey_soon()`
  and `send_ping()` (waits for the reply; also returns Ok when the session is gone) exist; the server has no way to
  start one except its limits. Pending check: `client/mod.rs` and `server/mod.rs` `reply()`. Client
  `adjust_window` result is stored but never used (window always re-opened to `config.window_size`).
- Server: `server::run_stream(config, stream, handler) -> RunningSession` (Future + `.handle()`);
  handler callbacks get data AND the `Channel<Msg>` read half gets it via `chan.send().await` → either
  drop the Channel or drain it. Unknown channel requests (incl. "break") are auto-rejected.
- Agent: `AgentClient::connect_env()` (unix), `connect_named_pipe(path)` / `connect_pageant()` (windows),
  `.dynamic()`, `request_identities()`, `handle.authenticate_publickey_with(user, key, hash, &mut agent)`.
- Keys: `russh::keys::decode_secret_key(text, passphrase)`, `PrivateKey::random(&mut russh::keys::key::safe_rng(), Algorithm::Ed25519)`,
  `ssh_key::private::RsaKeypair::random(rng, bits)`, `to_openssh(LineEnding::LF)`, `public_key().to_openssh()`,
  `fingerprint(HashAlg::Sha256).to_string()` = "SHA256:…".

Algorithms compiled into this build (features ring, rsa, dsa, des, flate2):
- kex: mlkem768x25519-sha256, curve25519-sha256(+@libssh.org), dh-gex-sha256, dh-group14-sha256,
  dh-group15/16/17/18-sha512, ecdh-sha2-nistp256/384/521, **dh-gex-sha1, dh-group1-sha1, dh-group14-sha1**.
- ciphers: chacha20-poly1305@openssh.com, aes128/256-gcm@openssh.com, aes128/192/256-ctr,
  **aes128/192/256-cbc, 3des-cbc**.
- MACs: hmac-sha2-256/512 (+etm), **hmac-sha1, hmac-sha1-etm@openssh.com**. No hmac-md5, no *-96, no umac.
- host keys: ed25519, ecdsa p256/384/521, rsa-sha2-512/256, **ssh-rsa (SHA-1)**, **ssh-dss** (dsa feature).
- NOT available: hmac-md5(-96), hmac-sha1-96, umac-*, hmac-ripemd160, arcfour*, blowfish-cbc, cast128-cbc,
  sntrup761x25519, GEX groups < 2048 bit, SSH protocol 1.

Other crates:
- russh-sftp 3.0.1 (Apache-2.0): `SftpSession::new(channel.into_stream())`; `write()` does NOT create/truncate →
  use `create()`; `File` is AsyncRead/AsyncWrite, `shutdown()` confirms pending writes.
- serialport 4.10.1 (MPL-2.0) without libudev enumerates from /sys/class/tty (panics if that dir is missing → guard).
  `TTYPort::pair()` gives a pty pair for tests. Reads honour `timeout` (TimedOut error).
- portable-pty 0.9.0 (MIT): blocking reader/writer; master is Send but not Sync; cloned killer only sends SIGHUP.

## Environment

- OpenSSH_9.6p1 at /usr/sbin/sshd, /usr/sbin/telnetd (inetutils), inetutils-inetd present.
- Port 2024 is used by something else on this machine: do not bind it.
- No stray daemons / `noctest-*` users existed at restart (checked).
