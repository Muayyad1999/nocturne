# Spec: `nocturne-server` — headless server mode

Nocturne is a desktop app first, but the same backend can run on a jump host
or a NOC server and be used from a browser. `nocturne-server` is that mode: a
thin HTTP + WebSocket adapter over the application's single RPC surface, with
the web UI embedded in the binary. It is also the vehicle for end-to-end tests
(Playwright drives the real UI against the real backend through it), so it has
to be boringly correct.

It holds network credentials. Treat every default as a security decision.

## What it adapts

```rust
// crates/nocturne-suite (already exists)
pub use nocturne_app::{App, AppBuilder, AppConfig, AppError, AppResult, Event};
pub fn start(config: AppConfig) -> AppResult<App>;

// nocturne_app
impl AppConfig { pub fn in_memory() -> AppConfig; pub fn at(dir: impl Into<PathBuf>) -> AppConfig; }
impl App {                                   // Clone, cheap
    pub async fn rpc(&self, method: &str, params: serde_json::Value) -> AppResult<serde_json::Value>;
    pub fn methods(&self) -> Vec<&'static str>;
    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<Event>;
    pub fn shutdown(&self);
}
pub struct Event { pub topic: String, pub payload: serde_json::Value, pub at: i64 }   // Serialize; `at` = ms since epoch
pub struct AppError { pub code: &'static str, pub message: String, pub details: Option<serde_json::Value> }  // Serialize
```

Read `crates/nocturne-app/src/{app.rs,error.rs}` for the exact shapes. The
browser side of this contract is `docs/dev/spec-ui.md` → "API client"; the UI
client is being written against it right now, so the wire format below is
fixed.

## Wire contract (fixed)

| Route | Behaviour |
|---|---|
| `POST /api/rpc` | Body `{"method": "...", "params": <any JSON, optional>}`. Auth required. Always `200` with `{"ok": true, "result": …}` or `{"ok": false, "error": {"code", "message", "details"?}}` when the request reached the app. A call may carry a name of its own (`X-Nocturne-Call`) and is then carried out once however often it is sent ("Once, and not twice", below). Transport-level failures use HTTP status **and** the same error envelope: `400` malformed JSON / missing method (`code: "invalid"`), `401` missing or wrong token (`"unauthorized"`), `403` origin/host check failed (`"forbidden"`), `413` body too large (`"invalid"`), `404` unknown path. |
| `GET /api/events` | WebSocket. Auth by `?token=…` query (browsers cannot set headers on WebSocket) **or** `Authorization: Bearer`. Optional `?topics=a.*,b.c` filter (comma list; a trailing `*` matches a prefix; absent = everything). Each text frame is one event `{"topic","payload","at"}`. If the client falls behind and events are dropped, send `{"topic":"events.lagged","payload":{"missed":N},"at":…}` so the UI can refetch. With `?heartbeat=1` the client is also sent a sign of life when nothing else happens ("The heartbeat", below). Server pings every 20 s; a client silent for 60 s is dropped, but not for a time in which the server itself stood still (a computer that slept): then it is asked first and has 60 s again. `503` while the engine does not answer. Close cleanly on shutdown. |
| `GET /api/health` | No auth. `{"status":"ok","version":"…"}` only — nothing about the data. |
| `GET /api/info` | Auth required. `{"version","methods": […]}`. |
| `GET /*` | The embedded UI (`ui/dist`). `index.html` is served for `/` with `Cache-Control: no-cache`; hashed files under `/assets/` get `public, max-age=31536000, immutable`; correct `Content-Type` for every file; an unknown top-level path returns `index.html` (the UI uses a hash router, but a typed link must not 404), a deeper one redirects to `/` because the page's asset URLs are relative, and a path that names a file (an extension, or under `/assets/`) is a plain `404` — a browser that asked for a script cannot use HTML. Never serve files from disk in release builds. |

### Once, and not twice

A browser keeps its connections for the next calls. When one of them breaks
under a call before the answer has begun, Chromium takes it for a connection
that had gone stale and sends the request again over a new one, a `POST` like
any other, and tells the page nothing. The server may have been at work on the
first for a minute by then. So the interface names every call that may change
something: `X-Nocturne-Call: <1 to 64 letters, digits, - and _>`, a new random
name for each.

* The first call of a name is carried out. One that comes with the same name and
  the same body, during it or within 15 minutes after its end, gets its answer,
  and the log says that it came twice.
* The same name with another body is a mistake: `400`.
* At most 32 MiB of answers are kept, in memory and nowhere else. Beyond that
  the oldest go and their names stay; a repetition is then refused with
  `409`, and not carried out. The error says what an interface says itself when
  an answer is lost (`code: "timeout"`, `details: {"outcome": "unknown"}`) and not
  `conflict`, which means that the application refused and did nothing.
* Keys typed into a terminal are kept apart from everything else, 50,000 names
  of each: busy typing does not push out the name of a payment.
* An answer may hold a secret. When the vault is locked every kept answer goes at
  once, and so does that of a call begun before and ended after, as soon as
  whoever waits has it. What the methods answer that are there to hand one out (a
  password made, a configuration in clear, what a device printed; the list is in
  `calls.rs`) is never kept, nor is any answer that was asked for with `redact:
  false`, whatever the method. Each time the name stays, and a repetition gets the
  `409`.
* A call that fails inside Nocturne without an answer is over like any other, and
  its name is forgotten with the rest.
* Without the header a call is what it always was. A script that repeats its
  calls after an error is welcome to name them.
* The names are forgotten when the server ends. A request repeated to a server
  that was started again in the meantime is a new one to it.

### The heartbeat

A network path can end without a word: a VPN that went, an uplink that fell, a
laptop that changed its Wi-Fi, a firewall that forgot the connection, a server
machine that froze. No `close` comes for minutes, and a page cannot see
WebSocket pings, so it would go on saying "online" while no alert can arrive.

A client that opens the stream with `?heartbeat=1` is sent

```json
{"topic": "events.heartbeat", "payload": {"interval_ms": 5000}, "at": 1798772400000}
```

once at the start, and then whenever no other text frame was sent to it for
`interval_ms` (5 s). It carries the interval so that no client needs a number
of its own. It is part of the transport and not an event of the application:
it never crosses the event bus, `topics=` does not filter it away, and the
interface hands it to no subscriber.

* **Only whoever asks gets it.** A script that reads one frame and takes it
  for the event it waited for must not be handed something else, so without
  the parameter the stream is exactly what it was. `heartbeat` takes `1`,
  `true`, `0` and `false`; anything else is refused with `400`. A script that
  wants to notice a dead connection is welcome to ask, and then skips the
  topic `events.heartbeat`.
* **A client that doubts the stream can ask.** The text message `heartbeat`,
  sent by the client, is answered with one at once. Any number of questions
  that are waiting get one answer. Everything else a client sends is ignored,
  as before.
* **A large event is announced.** A page sees a frame only when all of it has
  arrived, and over a slow line a large one would pass for silence. An event of
  more than 4 KiB is preceded by a heartbeat that says how many bytes follow:
  `{"interval_ms": 5000, "next_bytes": 812345}`.

**What it proves.** That the path carries bytes to the client; that the
server's process is scheduled; that the very task that would hand over the next
event is at its post, because the heartbeat is sent from the loop that takes
events off the bus and not from one beside it; and that the engine's store has
answered within the last 30 s. The last is asked once per interval for the
whole server (an empty query behind the lock every feature goes through), not
once per stream. If the store does not answer for 30 s the heartbeats stop, the
log says so, and new streams are refused with `503 unavailable`: a page then
says that the engine is offline, and goes on saying it until the engine
answers, instead of connecting again to something that will tell it nothing. A
question put while the last answer is too old is answered within a second of the
next one: a computer that wakes from sleep finds itself there for a moment. (A
feature that waits for a stuck store keeps its thread, and then the whole
runtime may stand still before the 30 s are over. Nothing is sent then either,
so the page comes to the same conclusion.)

**What it does not prove.** That any one feature does its work. A monitor whose
own task has died, or a rule that never fires, looks the same as a quiet
network from here; `monitor.status` and the feature's own page are where that
shows. And it says nothing of the way from the client to the server, except
when the client asked and was answered.

The cost for forty open pages is eight frames of a hundred bytes and a fifth of
an empty query in a second.

What the interface does with it is in `docs/dev/spec-ui.md`, "A connection that
dies without a word".

Auth: a bearer token, compared in constant time. Missing/wrong → `401`
with `WWW-Authenticate: Bearer`. The token is: `--token`, else
`NOCTURNE_TOKEN`, else the content of `<data-dir>/server.token`, which is
created on first start with 32 random bytes (hex) and mode `0600` on Unix.
The file is written in full under another name and linked into place, so
nobody (`nocturne-server token`, another start) ever reads it empty (on a
file system without hard links it is made in place, as before).

`serve` reads and makes nothing in the data directory before the
application holds its lock: the token file and the self-signed pair are
read or made only after `nocturne_suite::start` has locked the directory. A
start that finds the directory in use therefore fails ("already running")
having touched neither — it used to replace the running server's
certificate first, which that server took up at its next restart under a
fingerprint nobody had trusted. What can be judged from the command line
alone (plain HTTP on a reachable address, a supplied token's form) is still
refused before the database is opened.

## Security requirements

* **Default bind is `127.0.0.1`.** Binding to any non-loopback address
  without TLS is refused with a clear message unless `--allow-insecure-http`
  is given (a NOC LAN is not a trusted network: the token and every device
  password typed into the UI would cross it in clear text).
* **TLS**: `--tls-cert <pem> --tls-key <pem>`, or `--tls-self-signed`, which
  creates (and reuses) a self-signed certificate + key in the data directory
  (`server-cert.pem`, `server-key.pem`, key mode `0600`) valid for the bind
  address, `localhost` and the machine hostname, and prints its SHA-256
  fingerprint at start. rustls with the **ring** provider only — no
  `aws-lc-rs`, no OpenSSL, nothing that needs a C toolchain beyond what ring
  needs (check feature flags of whatever you add; `cargo tree -p
  nocturne-server -i aws-lc-rs` must find nothing).
* **DNS-rebinding and cross-site protection**: when bound to loopback, reject
  requests whose `Host` is not a loopback name/address (`localhost`,
  `127.0.0.1`, `[::1]`, with the right port) → `403`. On `/api/*`, when an
  `Origin` header is present it must match the request's own scheme+host+port
  → otherwise `403`. No CORS headers at all (the UI is same-origin).
* Request body limit 16 MiB; RPC call timeout none (long calls are legitimate;
  a client that stops waiting does not stop the call)
  but the connection must not be held by a slow-loris: header read timeout 15 s.
* Security headers on every response: `X-Content-Type-Options: nosniff`,
  `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`,
  `Cross-Origin-Opener-Policy: same-origin`, and on HTML a CSP:
  `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'`.
* The token never appears in logs. Log lines for requests show method, path
  (query stripped), status, duration, and for RPC the RPC method name — never
  params or results. Under a service manager standard output is a log too,
  so a token the operator supplied is not printed there (below).
* A panic in a handler must not take the server down (catch-panic layer →
  `500` with `code: "internal"`).

## Embedded UI

`rust-embed` over `../../ui/dist`. The UI may not have been built when the
crate is compiled (CI builds it first; a developer may not). A `build.rs`
makes that work: if `ui/dist/index.html` is missing, it embeds a small
built-in fallback page instead (from a directory inside this crate) that says,
in one sentence, that the UI was not built into this binary and how to build
it (`pnpm --dir ui build`). It must never write into `ui/` and must never
overwrite a real build. `cargo:rerun-if-changed` on `ui/dist`. A
`--ui-dir <path>` flag (debug and release) serves a directory from disk
instead, for UI development against a real backend.

## Library API

```rust
pub struct ServerOptions {
    pub bind: std::net::SocketAddr,           // default 127.0.0.1:7878
    pub token: String,
    pub tls: Option<Tls>,
    pub allow_insecure_http: bool,
    pub ui_dir: Option<std::path::PathBuf>,
}
pub enum Tls { Files { cert: PathBuf, key: PathBuf }, Pem { cert: String, key: String } }
pub struct ServerHandle { /* local_addr(), url() (with #token=…), shutdown().await */ }
pub async fn serve(app: nocturne_suite::App, options: ServerOptions) -> anyhow::Result<ServerHandle>;
```

`serve` returns once the listener is bound (port 0 supported — tests rely on
it). `shutdown` stops accepting, closes WebSockets, and resolves when in-flight
requests have finished or after 5 s.

## Binary `nocturne-server`

```
nocturne-server [serve] [--data-dir DIR] [--bind ADDR] [--port N] [--token T]
                [--tls-cert F --tls-key F | --tls-self-signed] [--allow-insecure-http]
                [--vault-password-file F] [--ui-dir DIR] [--open] [--log-level L]
nocturne-server call <method> [params-json] [--url URL] [--token T] [--data-dir DIR] [--insecure]
nocturne-server methods [--url …]
nocturne-server token [--data-dir DIR]          # print the token (creates it if needed)
```

* Default data directory: the platform data dir + `Nocturne` (`dirs`
  crate; the workspace declares `dirs = "7"`), overridable by `--data-dir`
  or `NOCTURNE_DATA_DIR`. `serve` writes `<data-dir>/server.json`
  (`{"url","pid"}`) while running and removes it on exit, so `call` finds a
  running instance without arguments.
* On start it prints exactly one line to stdout with the URL to open, e.g.
  `Nocturne is listening on http://127.0.0.1:7878/#token=…` (stdout only;
  logs go to stderr), so scripts can capture it. The link carries the token
  only when the token came from `<data-dir>/server.token`: one supplied with
  `--token` or `NOCTURNE_TOKEN` is the operator's already, and the line is
  then the address alone (`Nocturne is listening on
  http://127.0.0.1:7878/`). `--open` opens the browser with the token
  either way.
* `call` is a small scripting client: prints the result as pretty JSON on
  stdout and exits 0, or prints `error [code]: message` on stderr and exits 1
  when the method ran and failed, or 2 when it never ran at all (the server
  is unreachable, the address is wrong, the token is refused) — a script can
  then retry the second and not the first. Params may be given as a JSON argument or `-`
  for stdin. This is the automation hook for people who live in shells.
* Ctrl-C / SIGTERM → graceful shutdown (`app.shutdown()`, then the server).

### The master password at start (`--vault-password-file`)

A vault with a master password is locked after every start, and on a server
nobody sits at that means until the first person opens the interface: no device
is logged in to, no SNMP is read, and no channel whose address is in the vault is
told anything (`docs/dev/spec-way-back-in.md`). `--vault-password-file <file>`
unlocks it at start, before the address is printed.

* The file holds the password on **one line**, and nothing else. What Windows'
  own tools put around a line is taken off (CR LF, the byte order mark of
  Notepad, the UTF-16 that `>` in Windows PowerShell writes); spaces belong to
  the password, also the one that `echo password > file` at a command prompt
  writes in front of the `>`. An empty file, two lines, or more than 4 KiB are refused.
* The password itself has no option and no environment variable: every user of a
  machine can read the command lines on it, and a service manager keeps both.
* **A file that somebody else can read is refused**, and the server does not
  start (exit code 1, nothing opened yet): it would give away every credential
  while looking as if they were protected. Who can read it is found out like
  this (`src/vault_password.rs`), and the log says which it was (`checked=`):

  | | Checked | Not checked |
  |---|---|---|
  | **Windows** | Its access list, with what Windows brings along: `icacls <file> /save` writes the list down as Windows stores it, `whoami /user` says which account the server runs as, `Get-Acl` in PowerShell who owns the file (each asked only when the one before leaves somebody over). Only SYSTEM, the administrators, that account and the owner may be in it, with whatever permission: somebody who may only change the list can give himself the rest. An answer that cannot be read to its end is a refusal, and so is a file with no list (FAT, exFAT): keep it on NTFS. | Who is an administrator; who may read files for a backup; a share or a disk that is reached another way. The list is looked up by the file's path, a moment after the file was opened. |
  | **Linux, macOS** | The mode of the opened file: no permission for anybody but its owner. One exception, below. | Access lists that the mode does not show; root. |
  | anything else | nothing, and the log says "NOT CHECKED who else can read it" | |

  The refusal says what is wrong (the mode, or who is in the list) and the
  command that puts it right: `chmod 600`, or two `icacls` commands that take the
  file's own entries off and let in SYSTEM, the administrators and the server's
  account.
* A password that does not open the vault is an error in the log, and the server
  runs on with a locked vault: most likely somebody changed it in the interface,
  and the interface is where the right one can be entered. A vault without a
  master password is a warning.
* The log says that the file was used, never what it held. The audit trail has
  `vault.password_file {file}`.

**Windows.** A file made in the server's data directory (`%APPDATA%\Nocturne`,
of the account it runs as) is closed as it stands: the folder lets in that
account, SYSTEM and the administrators, and the file takes that over. Under
another account — a scheduled task that runs as SYSTEM or as an account of its
own — the refusal prints the commands with that account in them.

**systemd** hands the file over by itself, from a file that only root can read:

```ini
[Service]
User=nocturne
LoadCredential=vault-password:/etc/nocturne/vault-password
ExecStart=/usr/local/bin/nocturne-server --data-dir /var/lib/nocturne --vault-password-file ${CREDENTIALS_DIRECTORY}/vault-password
```

With `User=` such a file belongs to root and the service is let in by an access
list, which the mode shows as `0440`. That is accepted directly in
`$CREDENTIALS_DIRECTORY` and nowhere else: the directory is the service's own.

**What Nocturne itself writes with a mode** — `server.token`, `server-key.pem`,
`vault.key` — is `0600` on Unix. Windows has no modes: there each has the access
list of the data directory. In its usual place that lets in the account, SYSTEM
and the administrators. A folder named with `--data-dir` lets in whoever its own
list does, a new folder on `C:\` for example every user of the machine; Nocturne
does not check that, and does not claim to.

## Validation you must do

1. Integration tests in `tests/` using the library API on port 0 with an
   in-memory app (`AppConfig::in_memory()`), a real HTTP client and a real
   WebSocket client (add `reqwest` — workspace version, rustls/ring — and
   `tokio-tungstenite` as dev-dependencies; mind the ring-only rule):
   RPC success and app error envelopes (`devices.create` then `devices.list`;
   `devices.get` of a missing id → `not_found`); malformed body; unknown
   method; auth matrix (none / wrong / right; header and query for WS);
   host and origin checks; body limit; events arrive over WS after a
   mutating RPC (`devices.changed`), topic filters, the lagged notice (use a
   small channel or a burst), ping/idle handling, clean shutdown with an open
   socket; static file serving, caching headers, SPA fallback, security
   headers and CSP; the fallback page when no UI is embedded; `--ui-dir`.
2. TLS: start with a self-signed certificate and call it with a client that
   trusts exactly that certificate; check the non-loopback-without-TLS refusal.
3. The binary: spawn it with a temp data dir on port 0 (`--port 0` must print
   the real port), parse the printed URL, call `devices.list` through the
   `call` subcommand, check the token file permissions, send SIGTERM and
   expect exit code 0 and `server.json` removed.
   The master password from a file, against the program itself: used, refused
   when others can read it (on Windows with an entry for Everyone, elsewhere
   with a mode), no longer the right one, and of no use.
4. `cargo clippy -p nocturne-server --all-targets -- -D warnings` clean,
   `cargo fmt -p nocturne-server`, no `unsafe`.
5. `cargo check -p nocturne-server --target x86_64-pc-windows-gnu` (the
   target and mingw-w64 may already be installed; install them if not) — the
   signal handling and file-permission code must have Windows branches.
