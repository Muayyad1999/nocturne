# Spec: `nocturne-transport` — SSH, Telnet, serial and local-shell transports

Every interactive session in Nocturne — a human typing in a terminal tab, the
CLI driver scraping `show` output, the change pipeline pushing configuration,
the AI agent investigating — runs over one abstraction: a `Connection`, a
duplex byte stream with resize/break side-channels. This crate provides that
abstraction and its real-world implementations. (The lab simulator plugs in
its own `Connection`s through `Connection::pair`.)

## Public API (contract)

```rust
use bytes::Bytes;

// ------------------------------------------------------------ the connection
#[derive(Debug)]
pub enum Input  { Data(Bytes), Resize { cols: u16, rows: u16 }, Break, Close }
#[derive(Debug, Clone)]
pub enum Output { Data(Bytes), Closed { reason: Option<String> } }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportKind { Ssh, Telnet, Serial, Local, Sim }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]                           // a field missing from stored JSON reads as its default
pub struct ConnectionInfo {
    pub kind: Option<TransportKind>,
    pub peer: String,                       // "10.0.0.1:22", "COM3", "lab:R1": as asked for (a name stays a name)
    pub local_addr: Option<String>,         // Nocturne's end of its own socket to the device: "192.0.2.10:51234"
    pub peer_addr: Option<String>,          // the device's end of it, what `peer` reached: "[2001:db8::1]:22"
    pub server_banner: Option<String>,      // SSH identification string / pre-auth banner
    pub kex: Option<String>, pub cipher: Option<String>, pub mac: Option<String>,
    pub host_key_algorithm: Option<String>,
    pub host_key_fingerprint: Option<String>,   // "SHA256:…"
    pub legacy_crypto: bool,                // negotiated only thanks to the legacy algorithm set
    pub via: Vec<String>,                   // jump hosts traversed
}

pub struct Connection { /* info + channel ends */ }
impl Connection {
    /// Build a connection and the backend half a custom transport drives.
    pub fn pair(info: ConnectionInfo, buffer: usize) -> (Connection, Backend);
    pub fn info(&self) -> &ConnectionInfo;
    pub async fn send(&self, data: impl Into<Bytes>) -> Result<(), TransportError>;
    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), TransportError>;
    pub async fn send_break(&self) -> Result<(), TransportError>;
    /// Next chunk of output. `None` once the connection is closed and drained;
    /// the last item before `None` is `Output::Closed`.
    pub async fn recv(&mut self) -> Option<Output>;
    pub fn try_recv(&mut self) -> Option<Output>;
    pub fn split(self) -> (ConnectionWriter, ConnectionReader);
    pub async fn close(self);
}
#[derive(Clone)] pub struct ConnectionWriter { /* send / resize / send_break / close(&self) */ }
pub struct ConnectionReader { /* recv / try_recv / info */ }
/// The transport side of a `Connection`.
pub struct Backend {
    pub input: tokio::sync::mpsc::Receiver<Input>,
    pub output: tokio::sync::mpsc::Sender<Output>,
}

// ------------------------------------------------------------------- errors
#[derive(thiserror::Error, Debug)]
pub enum TransportError {
    Resolve(String), ConnectTimeout, Refused, Unreachable(String),
    HostKeyRejected(String),
    AuthFailed { tried: Vec<String>, server_methods: Vec<String> },
    NoCommonAlgorithm(String),              // message lists what the server offered
    Protocol(String), Io(std::io::Error), Closed, Timeout, Unsupported(String),
}
impl TransportError {
    /// Stable machine code for the UI: "resolve", "connect_timeout", "refused", "unreachable",
    /// "host_key", "auth", "algorithms", "protocol", "io", "closed", "timeout", "unsupported".
    pub fn code(&self) -> &'static str;
}

// ---------------------------------------------------------------------- SSH
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SshParams {
    pub host: String,
    pub port: u16,                           // default 22
    pub username: String,
    pub auth: Vec<SshAuth>,                  // tried in order
    pub jump: Vec<SshHop>,                   // ProxyJump chain, first hop first
    pub term: String,                        // default "xterm-256color"
    pub cols: u16, pub rows: u16,            // default 120 × 40
    pub connect_timeout_ms: u64,             // default 10_000
    pub keepalive_s: u64,                    // 0 = off, default 30
    pub legacy: LegacyCrypto,                // default Auto
}
pub struct SshHop { pub host: String, pub port: u16, pub username: String, pub auth: Vec<SshAuth> }
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SshAuth {
    Password { password: String },
    /// OpenSSH / PEM private key text (RSA, ECDSA, Ed25519), optionally encrypted.
    PrivateKey { key: String, passphrase: Option<String> },
    KeyFile { path: String, passphrase: Option<String> },
    /// Answers every keyboard-interactive prompt with `response`.
    KeyboardInteractive { response: String },
    /// Keys offered by the running ssh-agent (SSH_AUTH_SOCK / Pageant pipe).
    Agent,
    None,
}
pub enum LegacyCrypto {
    /// Modern algorithms first; if negotiation fails, retry once with the legacy set and flag the session.
    Auto,
    Never,
    Always,
}

pub struct PresentedKey { pub algorithm: String, pub fingerprint: String /* SHA256:… */, pub openssh: String }
#[async_trait::async_trait]
pub trait HostKeyVerifier: Send + Sync {
    /// Return Ok to continue, Err(reason) to abort the handshake.
    async fn verify(&self, host: &str, port: u16, key: &PresentedKey) -> Result<(), String>;
}
/// Accepts everything (tests, lab).
pub struct AcceptAnyHostKey;
/// Trust-on-first-use against an in-memory map; rejects changed keys.
pub struct MemoryKnownHosts { /* … */ }

/// The jump hosts in front of a device, signed in to; nothing is sent to the device itself.
pub struct JumpHosts { /* … */ }
impl JumpHosts {
    pub async fn connect(params: &SshParams, verifier: std::sync::Arc<dyn HostKeyVerifier>) -> Result<Option<JumpHosts>, TransportError>;  // None: `params` names none
    pub async fn tcp(&self, host: &str, port: u16) -> std::io::Result<impl AsyncRead + AsyncWrite + Send + Unpin>;
        // PermissionDenied: the jump host does not let it through; TimedOut; Other: it could not connect (closed, or no answer: it does not say which)
    pub async fn close(self);
}

/// An authenticated SSH connection that can open several channels.
pub struct SshSession { /* … */ }
impl SshSession {
    pub async fn connect(params: &SshParams, verifier: std::sync::Arc<dyn HostKeyVerifier>) -> Result<SshSession, TransportError>;
    pub fn info(&self) -> &ConnectionInfo;
    /// PTY + shell channel as a `Connection`.
    pub async fn shell(&self) -> Result<Connection, TransportError>;
    /// One-shot exec channel (no PTY).
    pub async fn exec(&self, command: &str, timeout: std::time::Duration) -> Result<ExecOutput, TransportError>;
    pub async fn sftp(&self) -> Result<Sftp, TransportError>;
    pub async fn close(self);
}
pub struct ExecOutput { pub stdout: Vec<u8>, pub stderr: Vec<u8>, pub exit_status: Option<u32> }
/// Shorthand: connect + shell. The session lives as long as the connection.
pub async fn connect_ssh(params: &SshParams, verifier: std::sync::Arc<dyn HostKeyVerifier>) -> Result<Connection, TransportError>;

pub struct Sftp { /* … */ }
impl Sftp {
    pub async fn list(&self, path: &str) -> Result<Vec<SftpEntry>, TransportError>;
    pub async fn stat(&self, path: &str) -> Result<SftpEntry, TransportError>;
    pub async fn read(&self, path: &str) -> Result<Vec<u8>, TransportError>;
    pub async fn write(&self, path: &str, data: &[u8]) -> Result<(), TransportError>;
    pub async fn download(&self, remote: &str, local: &std::path::Path, progress: Option<tokio::sync::mpsc::Sender<(u64, u64)>>) -> Result<u64, TransportError>;
    pub async fn upload(&self, local: &std::path::Path, remote: &str, progress: Option<tokio::sync::mpsc::Sender<(u64, u64)>>) -> Result<u64, TransportError>;
    pub async fn mkdir(&self, path: &str) -> Result<(), TransportError>;
    pub async fn remove(&self, path: &str) -> Result<(), TransportError>;   // file or empty dir
    pub async fn rename(&self, from: &str, to: &str) -> Result<(), TransportError>;
    pub async fn realpath(&self, path: &str) -> Result<String, TransportError>;
}
pub struct SftpEntry { pub name: String, pub path: String, pub is_dir: bool, pub is_link: bool, pub size: u64, pub modified: Option<i64>, pub permissions: Option<u32> }

/// Generate an Ed25519 or RSA key pair: (private key in OpenSSH format, public key line).
pub fn generate_keypair(kind: KeyKind, comment: &str) -> Result<(String, String), TransportError>;
pub enum KeyKind { Ed25519, Rsa3072, Rsa4096 }

// ------------------------------------------------------------------- Telnet
pub struct TelnetParams { pub host: String, pub port: u16 /* 23 */, pub term: String, pub cols: u16, pub rows: u16, pub connect_timeout_ms: u64 }
pub async fn connect_telnet(params: &TelnetParams) -> Result<Connection, TransportError>;

// ------------------------------------------------------------------- serial
pub struct SerialParams { pub port: String, pub baud: u32 /* 9600 */, pub data_bits: u8 /* 8 */, pub parity: Parity, pub stop_bits: u8 /* 1 */, pub flow: FlowControl }
pub enum Parity { None, Odd, Even }  pub enum FlowControl { None, Software, Hardware }
pub struct SerialPortInfo { pub name: String, pub description: String, pub manufacturer: Option<String>, pub usb_vid: Option<u16>, pub usb_pid: Option<u16> }
pub fn list_serial_ports() -> Vec<SerialPortInfo>;
pub async fn connect_serial(params: &SerialParams) -> Result<Connection, TransportError>;

// -------------------------------------------------------------- local shell
pub struct LocalParams { pub program: Option<String>, pub args: Vec<String>, pub cwd: Option<String>, pub cols: u16, pub rows: u16, pub env: Vec<(String, String)> }
/// The user's own shell in a PTY (ConPTY on Windows).
pub async fn connect_local(params: &LocalParams) -> Result<Connection, TransportError>;

// ------------------------------------------------- serving (lab exposure, tests)
pub mod serve {
    /// Called for every accepted session; return the connection to bridge it to, or None to refuse.
    #[async_trait::async_trait]
    pub trait SessionHandler: Send + Sync {
        async fn open(&self, peer: std::net::SocketAddr, user: Option<&str>, cols: u16, rows: u16) -> Option<super::Connection>;
    }
    pub struct SshServerConfig {
        pub bind: std::net::SocketAddr,
        /// user → password. Empty = accept any credentials.
        pub users: Vec<(String, String)>,
        /// OpenSSH private key; generated (Ed25519) when None.
        pub host_key: Option<String>,
        pub banner: Option<String>,
    }
    pub struct ServerHandle { /* local_addr(), shutdown().await ; also stops on drop */ }
    pub async fn serve_ssh(config: SshServerConfig, handler: std::sync::Arc<dyn SessionHandler>) -> Result<ServerHandle, super::TransportError>;
    pub async fn serve_telnet(bind: std::net::SocketAddr, handler: std::sync::Arc<dyn SessionHandler>) -> Result<ServerHandle, super::TransportError>;
}
```

All params structs implement `Default` with the defaults noted and
`#[serde(default)]`, so the UI can send partial JSON.

```rust
// ------------------------------------------- signing in over HTTP and RTSP
pub mod digest {
    pub struct Login { /* a name and a password; Debug prints "Login" */ }
    impl Login { pub fn new(name, password) -> Self; pub fn name(&self) -> &str; }
    pub enum Basic { Never /* default */, Allowed }
    pub struct Authorization { /* the value of the header; Debug prints "Authorization" */ }
    impl Authorization { pub fn as_bytes(&self) -> &[u8]; }
    pub struct SignIn { /* one client with one device */ }
    impl SignIn {
        pub fn new(login: Option<Login>, basic: Basic) -> Self;
        /// The line for this request, None while the device has not asked for one.
        pub fn sign(&mut self, method: &str, uri: &str) -> Result<Option<Authorization>, Refusal>;
        /// The answer was 401 with these WWW-Authenticate lines. Ok: send that request once more, signed.
        pub fn refused(&mut self, lines) -> Result<(), Refusal>;
        /// The device took the login.
        pub fn accepted(&mut self);
    }
    pub enum Refusal { NoLogin { realm }, Refused { realm }, OnlyBasic { realm }, Unknown { offered }, Unsendable }
    // The two halves by themselves, for a server that asks (the test camera):
    pub struct Challenge; pub fn challenges(lines) -> Vec<Challenge>;
    pub enum Algorithm { Md5, Sha256 }
}
```

## Behaviour requirements

**Signing in over HTTP and RTSP (`digest`).** RFC 7616, RFC 2617 before it,
RFC 7617 for `Basic`. It opens no connection and keeps nothing: it is given
what a device asked and gives back the line to send, so that RTSP, ONVIF and
every maker's web interface are signed in to by the same code.
* **An account is never locked by it.** A refused login is not sent again,
  whatever is asked afterwards: the object signs nothing any more, and trying
  again takes a new one. The only request sent twice by itself is one whose
  nonce was used up: the device says `stale=true`, or had taken this login
  before in the same realm and now names another nonce. Twice in a row at
  most.
* Of several challenges the strongest that can be answered is taken: SHA-256
  before MD5, without `-sess` before with it, the first of equals. `qop=auth`
  and none; `auth-int` alone, SHA-512-256 and unknown schemes are not
  answered. `-sess` keeps the first client nonce, `userhash=true` is done.
* `Basic` only where the caller allows it: over TLS, or after a person said so
  for this device.
* Names, passwords and realms are bytes: what a device sent in Latin-1 goes
  back as it came. A name with a control character is refused, because it could
  write a line of its own. No password stands in an error, and `Debug` prints
  neither half of a login.
* Limits, because the text is a stranger's: 8 KiB a line, 16 challenges, 32
  parameters each.

**SSH (`russh` 0.65, `ring` backend — read its source under
`~/.cargo/registry/src/` for the current API; it has changed a lot across
releases).**
* Old network gear is the whole point of `LegacyCrypto`. Find out exactly which
  legacy algorithms this russh build can negotiate (kex
  `diffie-hellman-group1-sha1` / `group14-sha1` / `group-exchange-sha1`, host
  keys `ssh-rsa` (SHA-1) / `ssh-dss`, ciphers `aes*-cbc` / `3des-cbc`, MACs
  `hmac-sha1` / `hmac-md5`…), enable every one it supports in the legacy
  preference set, and document which common legacy algorithms are *not*
  available. `Auto` must retry transparently and set
  `ConnectionInfo::legacy_crypto`; `NoCommonAlgorithm` must say what the
  server offered so the user can act.
* Auth methods tried in order; if the server only offers
  keyboard-interactive, a `Password` entry is used to answer it (very common
  on network devices). `AuthFailed` reports what was tried and what the
  server advertised.
* Jump hosts: each hop authenticated independently, next hop reached through
  `direct-tcpip`; up to 5 hops.
* Shell: request PTY with the given term/size, then shell; `Input::Resize`
  → window-change; `Input::Break` → RFC 4335 break request; keepalives;
  clean `Output::Closed { reason }` on EOF/exit/failure (include the exit
  status or disconnect message when known). Back-pressure must not deadlock:
  a slow reader must not stall keepalives.
* A session never relies on the connection to hold what is in flight. russh
  writes everything it has to send before it reads again, so two russh
  sessions facing each other — our client and `serve_ssh`, either of them
  and any other russh-based peer, a session and the one it tunnels through a
  jump host — each with more to send than the connection buffers, wait for
  each other for good, keep-alives included (most likely what froze a test on
  a Windows CI runner, though that was not reproduced on Windows; on Linux it
  took loopback buffers held to a few hundred kilobytes). The transport of
  every session, client and server, is therefore read by a task of its own
  (`drain.rs`): up to 32 MiB (client) or 8 MiB (server) is taken off it while
  the session is busy. That is what the windows let a peer that keeps to them
  have in flight on 16 busy channels of the client (2 MiB each), and twice
  what they let reach the server (at most 16 channels of 256 KiB); beyond it
  the session stops reading after all. Bulk traffic in both directions must
  get through a connection that buffers next to nothing, whether or not the
  other end reads while it writes (OpenSSH does, a plain russh peer does
  not).
* Keys are renewed before they have carried their limit, however many
  channels are open, and a scheduled key re-exchange must not end the
  session; see "Key re-exchanges" below.
* SFTP via `russh-sftp` (add it to the crate's `Cargo.toml`).
* Agent auth: implement if russh exposes a usable agent client on both Unix
  and Windows; otherwise return `Unsupported` on the missing platform.

**Key re-exchanges.** The side that starts one keeps taking the other side's
channel messages until that side's own KEXINIT arrives (they were sent before
it knew), but russh 0.65 takes at most twice its configured `window_size` of
them, counted as message payload (a channel's data plus 9 bytes of header, 13
for extended data), and then ends the session with `Error::Pending`
("Pending buffer limit reached"). The other side may have a whole window in
flight on every channel, and every channel's first window is `window_size`:
two channels with full windows pass the limit by their headers alone, three
with two thirds of theirs. Only the side that starts an exchange is held to
this; answering one is not. OpenSSH has no such limit: `sshd` re-keying with
8 MB of Nocturne's input in flight on four channels, and `ssh` set to re-key
every 64 KiB against `serve_ssh` while 8 MB of output came back, both carried
on. But when Nocturne's client started the exchange with 8 MB of `sshd`'s
output in flight on four channels, its own russh ended the session: whoever
the peer, the limit is on the side that starts.

What one set of keys may carry is a gibibyte either way, whatever the cipher
(`rekey::KEY_LIMIT`). That is what OpenSSH allows the ciphers it treats as
having 8-byte blocks, 3des-cbc (which the legacy set offers) and
chacha20-poly1305 — OpenSSH 9.6's `ssh -v` says "rekey out after 134217728
blocks" for both, and 4294967296 blocks of 16 bytes (64 GiB) for AES — and
what RFC 4344 §3.2 advises for 64-bit block ciphers, for which renewing
every 2^16 blocks (512 KiB) "may be too expensive". It also keeps a key far
from 2^32 packets (RFC 4344 §3.1), at which chacha20-poly1305 would reuse a
nonce: russh lets the sequence number wrap. Waiting for a safe moment must
therefore end somewhere.

* The client asks for new keys after half a gibibyte either way or an hour,
  whichever comes first (with the legacy algorithm set on volume only),
  counting the bytes russh reads and writes since the last completed
  exchange, whichever side started it. russh's own automatic re-keying is
  off: a due exchange is asked for only while at most one channel is open,
  so that the server can have one window (2 MiB) in flight, half the 4 MiB
  limit — headers included, unless the server cuts that window into packets
  of fewer than 9 bytes each. A channel counts from before it is asked for
  until the server closes it or Nocturne lets go of it, which it does only
  once the channel's CLOSE is queued: also when a channel is given up on
  while it is being set up (dropping a russh channel does not close it). The
  server may still be sending on a channel Nocturne let go of until that
  CLOSE reaches it, and russh never says when the server's answer arrives, so
  after such a channel a ping round trip comes first: what the server sent
  before answering it has arrived by then. With two or more channels open, a
  due exchange waits until only one is left (in the application every
  session has one: a shell, or the SFTP browser's channel; each jump host
  carries one tunnel). If a channel's opening was given up on before the
  answer came, or its CLOSE could not be queued within two seconds, it may be
  open uncounted, and that session asks for no more scheduled exchanges.
* Once the keys have carried a gibibyte either way, the client asks at once,
  however many channels are open, without waiting for a ping or for a channel
  being opened. A session with two busy channels and a server that never
  re-keys would otherwise use one key for ever (a second shell open beside an
  8 MiB flood: no exchange at all before this limit). If the server has more
  than 4 MiB on its way at that moment — two or more channels with full
  windows — russh ends the session (below): the price of never using a key
  past its limit.
* `serve_ssh` answers the exchanges its clients start, and starts one only
  once the keys have carried a gibibyte either way (its russh limits; never
  on time). russh counts payload, so a client that renews at a gibibyte by
  its own count gets there first: OpenSSH with chacha20-poly1305, which
  counts headers and padding too, and Nocturne's client, which counts what
  crosses the wire and asks from half a gibibyte. Choosing a window that
  makes an exchange the server starts safe cannot work. A client may have
  `WINDOW` (256 KiB) in flight on each of up to `MAX_CHANNELS` (16) channels,
  4 MiB, against a limit of 2 × `WINDOW` = 512 KiB; both follow the same
  `window_size`, which is also every channel's first window
  (`adjust_window` only sets the windows re-opened later), so N busy
  channels have N/2 times the limit in flight whatever the window. Only a
  client that lets its keys carry more meets the server's exchange (one that
  never renews them, or OpenSSH with AES, which renews after 64 GiB), and
  only with more than 512 KiB of input on its way at that moment does russh
  end its connection.
* Should russh end a session this way, every channel closes with
  "connection lost: the SSH library ended the session during a key
  re-exchange Nocturne started, as more data was in flight from the server
  than it holds meanwhile" — never a generic failure. Nothing is reconnected
  or sent again on its own: a command sent twice can apply a configuration
  twice.
* What Nocturne cannot prevent: a peer built on russh that starts an
  exchange while Nocturne has several busy channels toward it may be ended
  by its own russh. Nocturne then sees the connection closed ("connection
  closed by remote host"), with no reason it can tell apart from any other.
  Bounding what Nocturne keeps in flight across all channels would need
  acknowledgements russh 0.65 does not give the application (a window
  adjustment reaches the handler without its amount; a ping per batch would
  stall against devices that never answer global requests). The cure is in
  russh: hold the other side to the windows actually granted rather than to
  2 × `window_size`, and let a client choose the windows it re-opens (its
  `adjust_window` result is ignored today).

**Telnet.** Proper option negotiation state (RFC 854/855/1143-style: never
loop): accept server `WILL ECHO` / `WILL SGA`, answer `DO TTYPE` with the
terminal type and `DO NAWS` with the window size (and send NAWS again on
resize), refuse everything else; strip IAC sequences and sub-negotiations from
the data stream even when split across TCP segments; escape `0xFF` in outgoing
data; send `\r\0`/`\r\n` correctly, and a line feed on its own as `\r\n`: it
is what Enter is on most platforms, and a device that keeps to the standard
waits for ever after it; `Input::Break` → `IAC BRK`.

**Serial.** `serialport` crate (add it; avoid a hard libudev requirement —
prefer `default-features = false` if port listing still works, and say what
you chose). Blocking IO isolated on dedicated threads. `Input::Break` → line
break for 250 ms (how Cisco ROMMON/password recovery is entered).

**Local shell.** `portable-pty` (add it). Default program: `$SHELL` or
`/bin/bash` on Unix; `powershell.exe` on Windows.

**Serving.** `serve_ssh` uses russh's server side: password auth against
`users`, PTY + shell requests, window-change forwarded as `Input::Resize`,
bytes pumped both ways until either side closes. `serve_telnet` negotiates
`WILL ECHO` + `WILL SGA` (character mode) and pumps. Both must handle many
concurrent sessions.

**Where a session comes from (`local_addr`, `peer_addr`).** Where this crate
opens a TCP socket to the device itself (SSH and Telnet with no jump host),
`ConnectionInfo` names both ends of that socket as the operating system
reports them once it is connected, before any protocol runs over it.
`local_addr` is Nocturne's end: the address the device sees the session come
from, unless something on the way translates it, which nothing on this side
can see. `peer_addr` is the device's end: the address `peer` was resolved to
and reached. A name may resolve to several addresses; `peer_addr` is the one
that answered, and `peer` stays what was asked for, as given. With
`LegacyCrypto::Auto` the retry opens a socket of its own, and its ends are
the ones reported.

Both are `ip:port` in the form `peer` gives an address (`192.0.2.10:51234`,
`[2001:db8::10]:51234`), written as the address travels in packets: an IPv6
zone (`%eth0`, `%3`) numbers an interface of this host and never reaches the
device, so it is left out, and an IPv4 address that an IPv6 socket carries
(`::ffff:192.0.2.1`) is written as the IPv4 address it is on the wire.

Both are `None`:

* through a jump host. The socket that reaches the device is the last jump
  host's, the device sees the session come from that host, and nothing on
  Nocturne's side can name either end of it. Nocturne's own socket to the
  first hop is not recorded in their place: it is not what the device sees,
  and a reader would take it for that. `via` says the session went through
  jump hosts, and the reach walk (`spec-radio.md`, step 1 of "The walk") uses
  neither field then;
* for serial and local sessions, which have no socket;
* for an end the operating system will not name (the call fails, as it does
  on a socket already reset): never a stand-in, which would be read as the
  address the device sees.

A session made with `Connection::pair` carries whatever its maker puts in the
two fields. The transport fills neither for a simulated session (`sim`); the
lab and the core's fakes name the simulated addresses themselves
(`spec-radio.md`: "In-band management", D3b). Because `ConnectionInfo` is
`#[serde(default)]`, JSON stored before the fields existed reads both as
`None`, "not known"; a `None` is written as `null`.

## Validation you must do

1. In-process tests (run anywhere): client ↔ `serve_ssh` round trips (password
   auth ok/fail, key auth, resize propagation, large output, close reasons,
   host-key verifier accept/reject/TOFU-changed); `connect_telnet` ↔
   `serve_telnet`, plus a raw TCP fake that sends awkward IAC sequences split
   across writes; `connect_local` running `printf`/`echo`; `Connection::pair`
   semantics; a jump-host test chaining two in-process servers; megabytes
   echoed on several shells at once, over sockets and over an in-memory pipe
   that holds a couple of kilobytes (the operating system's socket buffers
   must not be what makes it work) — our client with our server, and each of
   them with a plain russh peer that stops reading while it writes, so that
   each end is shown to keep reading on its own. Key re-exchanges with
   megabytes in flight, put there by a link that holds one direction back
   while the exchange starts: one that falls due while four shells have a
   window of output on the way waits, and happens once one shell is left;
   shells closed with output still on the way hold it back until the ping
   has come back; a channel given up on before the server answered holds
   scheduled ones back; one session with one shell re-keys on volume, under
   load, and on time, when idle; with a second shell open throughout, keys
   are still renewed each time they reach their limit; a shell given up on
   after its channel opened has the channel closed; a session russh ends
   during one says so; and, as the reason `serve_ssh` starts one only at the
   key limit, a server made to start one early with four shells' windows of
   input in flight loses the connection (this test failing would mean russh
   lifted the limit). Where a session comes from:
   for SSH and Telnet, `local_addr` is the client address `serve_ssh` /
   `serve_telnet` handed its session handler and `peer_addr` the address the
   server listens on; a host name stays the name in `peer` while `peer_addr`
   is the address that answered; over IPv6 both are bracketed (skipped where
   the machine has no IPv6); a `LegacyCrypto::Auto` retry names its own
   socket, the one the server's handler saw; through a jump host, for serial
   and for a local shell both are `None`; a reset socket's peer is `None`, not
   a stand-in; JSON without the fields reads them as `None`, and a `None` is
   written as `null`.
2. **Interoperability with real daemons on this machine** (skip, don't fail,
   when they are missing): start a private OpenSSH `sshd` on a high port
   (`/usr/sbin/sshd -D -e -f <temp config> -p <port>`, own host keys, a
   temporary system user you create and delete as root, or `PermitRootLogin`
   with an `AuthorizedKeysFile` in a temp dir) and test password,
   public-key, keyboard-interactive, exec, SFTP (list/upload/download/rename/
   remove), and jump-host through the same daemon. Then restart it with
   **only legacy algorithms enabled** (`KexAlgorithms`, `Ciphers`, `MACs`,
   `HostKeyAlgorithms`, `PubkeyAcceptedAlgorithms` restricted to the old
   sets, one family at a time) and prove `LegacyCrypto::Auto` connects and
   flags it while `Never` fails with a helpful `NoCommonAlgorithm`. Also test
   Telnet against `inetutils-telnetd` if you can get it to run on a high port
   (e.g. via a tiny inetd-style wrapper), otherwise say so.
3. `cargo clippy -p nocturne-transport -- -D warnings` clean; no `unsafe`
   (the serial/pty crates' own unsafe is fine).

## Constraints

* Dependencies already declared: `tokio`, `russh`, `thiserror`, `async-trait`,
  `bytes`, `tracing`, `serde`. You will need to add `russh-sftp`,
  `serialport`, `portable-pty` (explicit versions, checked with `cargo
  search`) and may add small pure-Rust helpers if essential. Everything must
  build on Windows, macOS and Linux without a C toolchain beyond what `ring`
  needs — verify at least `cargo check --target x86_64-pc-windows-gnu -p
  nocturne-transport` (run `rustup target add x86_64-pc-windows-gnu`;
  `mingw-w64` can be installed with apt) and report the outcome.
