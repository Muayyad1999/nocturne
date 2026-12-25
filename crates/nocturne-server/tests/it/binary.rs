//! The program itself: `serve`, `call`, `methods`, `token`.
//!
//! The library is tested everywhere else; these tests run the real binary, so
//! that what a person types in a terminal is covered too — the line it prints,
//! the files it leaves behind, the exit statuses, and what happens on Ctrl-C.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const BINARY: &str = env!("CARGO_BIN_EXE_nocturne-server");

/// A `nocturne-server serve` that is killed when the test ends.
struct Running {
    child: Child,
    url: String,
    token: String,
}

impl Running {
    /// Start on a free port in `data_dir` and wait for the line it prints.
    fn start(data_dir: &Path) -> Running {
        Running::start_with(data_dir, &[])
    }

    /// The same with more arguments.
    fn start_with(data_dir: &Path, more: &[&str]) -> Running {
        let (child, line) = spawn_and_read_line(data_dir, more, &[]);
        let url = line
            .split_whitespace()
            .find(|word| word.starts_with("http"))
            .unwrap_or_else(|| panic!("no address in `{line}`"))
            .to_string();
        let (url, token) = url
            .split_once("#token=")
            .expect("the address carries a token");
        Running {
            child,
            url: url.to_string(),
            token: token.to_string(),
        }
    }

    fn api(&self, path: &str) -> String {
        format!("{}{path}", self.url)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Start `serve` on a free port in `data_dir` and read the first line of its
/// standard output: the address, and nothing else goes there, so a script
/// can read it.
fn spawn_and_read_line(data_dir: &Path, more: &[&str], env: &[(&str, &str)]) -> (Child, String) {
    let mut child = Command::new(BINARY)
        .args(["--data-dir", &data_dir.display().to_string(), "--port", "0"])
        .args(more)
        .envs(env.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the server binary runs");
    let mut stdout = child.stdout.take().expect("stdout");
    let line = read_line(&mut stdout, Duration::from_secs(30))
        .unwrap_or_else(|| panic!("the server printed no address"));
    (child, line)
}

/// Read one line, giving up after `patience`.
fn read_line(stdout: &mut impl Read, patience: Duration) -> Option<String> {
    let deadline = Instant::now() + patience;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while Instant::now() < deadline {
        match stdout.read(&mut byte) {
            Ok(0) => return None,
            Ok(_) if byte[0] == b'\n' => return Some(String::from_utf8_lossy(&line).to_string()),
            Ok(_) => line.push(byte[0]),
            Err(_) => return None,
        }
    }
    None
}

fn run(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(BINARY)
        .args(args)
        .output()
        .expect("the binary runs");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn serve_prints_one_line_a_script_can_use_and_leaves_its_files_behind() {
    let dir = tempfile::tempdir().unwrap();
    let server = Running::start(dir.path());

    // Port 0 means "pick one", and the line must carry the real port.
    assert!(
        server.url.starts_with("http://127.0.0.1:"),
        "{}",
        server.url
    );
    let port: u16 = server
        .url
        .trim_end_matches('/')
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(port > 0);
    assert_eq!(server.token.len(), 64, "a 32-byte token in hexadecimal");

    for name in ["nocturne.db", "server.token", "server.json", "vault.key"] {
        assert!(
            dir.path().join(name).exists(),
            "{name} should have been created"
        );
    }
    // The token and the vault key are secrets: nobody else may read them.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in ["server.token", "vault.key"] {
            let mode = std::fs::metadata(dir.path().join(name))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "{name} is readable by others");
        }
    }

    // `server.json` is how `call` finds a running instance without arguments.
    let instance: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("server.json")).unwrap())
            .unwrap();
    assert_eq!(
        instance["url"].as_str().unwrap().trim_end_matches('/'),
        server.url.trim_end_matches('/')
    );
    assert!(instance["pid"].as_u64().unwrap() > 0);
}

#[test]
fn call_is_a_client_for_scripts() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().display().to_string();
    let server = Running::start(dir.path());

    // No URL and no token: it finds the instance through the data directory.
    let (code, out, _) = run(&["call", "devices.list", "--data-dir", &data]);
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap(),
        serde_json::json!([])
    );

    // Parameters as an argument; the result is the only thing on stdout, so
    // it can be piped straight into another program.
    let (code, out, _) = run(&[
        "call",
        "devices.create",
        r#"{"name":"CORE-SW1","address":"10.0.0.1"}"#,
        "--data-dir",
        &data,
    ]);
    assert_eq!(code, 0, "{out}");
    let created: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(created["name"], "CORE-SW1");

    let (code, out, _) = run(&["call", "devices.list", "--data-dir", &data]);
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // An application error exits 1 and explains itself on standard error,
    // leaving standard output clean.
    let (code, out, err) = run(&[
        "call",
        "devices.get",
        r#"{"id":"gone"}"#,
        "--data-dir",
        &data,
    ]);
    assert_eq!((code, out.trim()), (1, ""));
    assert!(err.contains("not_found"), "{err}");

    // A call that never arrives is a different kind of failure: exit 2.
    let (code, _, err) = run(&[
        "call",
        "devices.list",
        "--url",
        "http://127.0.0.1:1/",
        "--token",
        "x",
    ]);
    assert_eq!(code, 2, "{err}");

    // The right token is required even from the command line. A refusal at
    // the door is exit 2, like an unreachable server: the method never ran,
    // which is what a script needs to tell apart from "it ran and said no".
    let (code, _, err) = run(&[
        "call",
        "devices.list",
        "--url",
        &server.api(""),
        "--token",
        "wrong",
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("unauthorized"), "{err}");

    // `methods` lists what this build can do.
    let (code, out, _) = run(&["methods", "--data-dir", &data]);
    assert_eq!(code, 0);
    assert!(
        out.contains("devices.list") && out.contains("app.info"),
        "{out}"
    );
}

#[test]
fn token_prints_the_token_and_creates_one_when_there_is_none() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().display().to_string();

    let (code, first, _) = run(&["token", "--data-dir", &data]);
    assert_eq!(code, 0);
    assert_eq!(first.trim().len(), 64);
    assert!(dir.path().join("server.token").exists());

    // Asking again gives the same token: it is the instance's identity, not a new one each time.
    let (_, again, _) = run(&["token", "--data-dir", &data]);
    assert_eq!(again.trim(), first.trim());
}

#[test]
fn a_public_bind_without_tls_is_refused_with_a_way_forward() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _, err) = run(&[
        "--data-dir",
        &dir.path().display().to_string(),
        "--bind",
        "0.0.0.0",
        "--port",
        "0",
    ]);
    assert_ne!(code, 0, "it must not serve the network in clear text");
    let err = err.to_lowercase();
    assert!(
        err.contains("clear text") || err.contains("plain http"),
        "{err}"
    );
    // And it says what to do instead, rather than only refusing.
    assert!(err.contains("tls") || err.contains("https"), "{err}");
    assert!(err.contains("allow-insecure-http"), "{err}");
}

#[cfg(unix)]
#[test]
fn ctrl_c_stops_it_cleanly_and_it_tidies_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut server = Running::start(dir.path());
    let instance = dir.path().join("server.json");
    assert!(instance.exists());

    // SIGTERM is what a service manager sends, and Ctrl-C is the same path.
    let pid = server.child.id().to_string();
    let signalled = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .expect("kill runs");
    assert!(signalled.success());

    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        match server.child.try_wait().unwrap() {
            Some(status) => break status,
            None if Instant::now() > deadline => panic!("the server did not stop within 20 s"),
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    assert!(
        status.success(),
        "a signalled shutdown is not a failure: {status}"
    );
    assert!(
        !instance.exists(),
        "server.json should be removed on the way out"
    );

    // The data directory is usable again: nothing is left locked.
    let second = Running::start(dir.path());
    assert!(second.url.starts_with("http://"));
}

#[test]
fn two_instances_cannot_share_a_data_directory() {
    let dir = tempfile::tempdir().unwrap();
    let _first = Running::start(dir.path());

    let (code, _, err) = run(&[
        "--data-dir",
        &dir.path().display().to_string(),
        "--port",
        "0",
    ]);
    assert_ne!(code, 0, "the second instance must refuse");
    assert!(
        err.to_lowercase().contains("already running"),
        "the refusal should say why: {err}"
    );
}

#[test]
fn a_start_refused_because_the_directory_is_in_use_leaves_its_certificate_and_token_alone() {
    let dir = tempfile::tempdir().unwrap();
    let _first = Running::start_with(dir.path(), &["--tls-self-signed"]);
    let files = ["server-cert.pem", "server-key.pem", "server.token"];
    let before: Vec<Vec<u8>> = files
        .iter()
        .map(|name| std::fs::read(dir.path().join(name)).unwrap())
        .collect();

    // Another address: the stored certificate does not name it, so a start
    // that got as far as the certificate would replace it.
    let (code, out, err) = run(&[
        "--data-dir",
        &dir.path().display().to_string(),
        "--tls-self-signed",
        "--bind",
        "127.0.0.2",
        "--port",
        "0",
    ]);
    assert_ne!(code, 0, "the second instance must refuse");
    assert!(err.to_lowercase().contains("already running"), "{err}");
    assert_eq!(out, "", "nothing is announced");
    assert!(
        !err.contains("fingerprint"),
        "no certificate was made or announced: {err}"
    );
    for (name, before) in files.iter().zip(before) {
        assert_eq!(
            std::fs::read(dir.path().join(name)).unwrap(),
            before,
            "{name} was rewritten by a start that was refused"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_refused_because_the_directory_is_in_use_writes_nothing_into_it() {
    let dir = tempfile::tempdir().unwrap();
    // The desktop application, say: it holds the directory and keeps no
    // token and no certificate there.
    let app = nocturne_suite::start(nocturne_suite::AppConfig::at(dir.path())).unwrap();

    let (code, _, err) = run(&[
        "--data-dir",
        &dir.path().display().to_string(),
        "--tls-self-signed",
        "--port",
        "0",
    ]);
    assert_ne!(code, 0, "the directory is in use");
    assert!(err.to_lowercase().contains("already running"), "{err}");
    for name in [
        "server.token",
        "server-cert.pem",
        "server-key.pem",
        "server.json",
    ] {
        assert!(
            !dir.path().join(name).exists(),
            "{name} was written by a start that was refused"
        );
    }
    app.shutdown();
}

#[test]
fn a_token_the_operator_supplied_is_not_printed_back() {
    let supplied = "supplied-token-1234567890";
    for (more, env) in [
        (&["--token", supplied][..], &[][..]),
        (&[][..], &[("NOCTURNE_TOKEN", supplied)][..]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut child, line) = spawn_and_read_line(dir.path(), more, env);
        let _ = child.kill();
        let _ = child.wait();
        // Under a service manager standard output is a log; the operator
        // already has the token, so the line is the address alone.
        assert!(!line.contains(supplied), "{line}");
        assert!(!line.contains("#token="), "{line}");
        let url = line
            .split_whitespace()
            .find(|word| word.starts_with("http://127.0.0.1:"))
            .unwrap_or_else(|| panic!("no address in `{line}`"));
        assert!(url.ends_with('/'), "{line}");
    }
}

// ------------------------------------------------- the master password at start

const MASTER: &str = "correct horse battery";

/// A server that writes its log where a test can read it.
struct Logged {
    child: Child,
    log: std::path::PathBuf,
}

impl Logged {
    fn start(data_dir: &Path, more: &[&str]) -> Logged {
        let log = data_dir.join("server.log");
        let mut child = Command::new(BINARY)
            .args(["--data-dir", &data_dir.display().to_string(), "--port", "0"])
            .args(more)
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&log).expect("a log file"))
            .spawn()
            .expect("the server binary runs");
        let mut stdout = child.stdout.take().expect("stdout");
        let line = read_line(&mut stdout, Duration::from_secs(60));
        let server = Logged { child, log };
        assert!(line.is_some(), "it did not start: {}", server.log());
        server
    }

    fn log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

impl Drop for Logged {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Call a method of the server running on `data_dir`, as a script would.
fn call(data_dir: &Path, method: &str, params: &str) -> Value {
    let data = data_dir.display().to_string();
    let (code, out, err) = run(&["call", method, params, "--data-dir", &data]);
    assert_eq!(code, 0, "{method}: {err}");
    serde_json::from_str(&out).expect("the result is JSON")
}

/// A data directory whose vault has a master password, with nobody on it.
fn with_a_master_password() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let _server = Running::start(dir.path());
    call(
        dir.path(),
        "vault.set_password",
        &serde_json::json!({"new": MASTER}).to_string(),
    );
    dir
}

/// A file beside it that nobody but this account can read. On Windows the
/// folder of the account's own sees to that; elsewhere the mode does.
fn password_file(dir: &Path, content: &str) -> String {
    let file = dir.join("vault password.txt");
    std::fs::write(&file, content).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    file.display().to_string()
}

fn audited(data_dir: &Path) -> String {
    call(data_dir, "audit.list", "{}").to_string()
}

#[test]
fn a_server_given_the_master_password_in_a_file_starts_with_an_open_vault() {
    let dir = with_a_master_password();
    {
        let _server = Logged::start(dir.path(), &[]);
        assert_eq!(
            call(dir.path(), "vault.state", "{}")["state"],
            "locked",
            "without the file it waits for somebody"
        );
    }
    let file = password_file(dir.path(), &format!("{MASTER}\r\n"));
    let server = Logged::start(dir.path(), &["--vault-password-file", &file]);
    assert_eq!(call(dir.path(), "vault.state", "{}")["state"], "unlocked");

    // The log says that it was used, how the file was looked at, and never
    // what it held. Neither does the audit trail.
    let log = server.log();
    assert!(
        log.contains("the vault was unlocked with the master password in this file"),
        "{log}"
    );
    assert!(log.contains("checked="), "{log}");
    let trail = audited(dir.path());
    assert!(trail.contains("vault.password_file"), "{trail}");
    for said in [&log, &trail] {
        assert!(!said.contains(MASTER), "{said}");
    }
}

#[test]
fn a_password_file_others_can_read_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let file = password_file(dir.path(), MASTER);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    #[cfg(windows)]
    {
        let granted = Command::new("icacls")
            .args([&file, "/grant", "*S-1-1-0:R"])
            .output()
            .unwrap();
        assert!(granted.status.success(), "{granted:?}");
    }

    let data = dir.path().join("data");
    let (code, out, err) = run(&[
        "--data-dir",
        &data.display().to_string(),
        "--port",
        "0",
        "--vault-password-file",
        &file,
    ]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "", "nothing is served");
    assert!(err.contains(&file), "it names the file: {err}");
    // What is wrong with it, and the command that puts it right.
    #[cfg(unix)]
    assert!(err.contains("0644") && err.contains("chmod 600"), "{err}");
    #[cfg(windows)]
    assert!(err.contains("Everyone") && err.contains("icacls"), "{err}");
    assert!(!err.contains(MASTER), "{err}");
    assert!(
        !data.join("nocturne.db").exists(),
        "refused before anything is opened"
    );
}

#[test]
fn a_password_file_that_no_longer_fits_does_not_keep_anybody_out() {
    let dir = with_a_master_password();
    let file = password_file(dir.path(), "changed since\n");
    let server = Logged::start(dir.path(), &["--vault-password-file", &file]);
    assert_eq!(call(dir.path(), "vault.state", "{}")["state"], "locked");
    let log = server.log();
    assert!(
        log.contains("did not open the vault") && log.contains("in the interface"),
        "{log}"
    );
    assert!(!log.contains("changed since"), "{log}");
    let trail = audited(dir.path());
    assert!(trail.contains("vault.wrong_password"), "{trail}");
    assert!(!trail.contains("changed since"), "{trail}");

    // The way in that is left is the one everybody else has.
    let opened = call(
        dir.path(),
        "vault.unlock",
        &serde_json::json!({"password": MASTER}).to_string(),
    );
    assert_eq!(opened["state"], "unlocked");
}

#[test]
fn a_password_file_for_a_vault_without_a_password_is_said_to_be_of_no_use() {
    let dir = tempfile::tempdir().unwrap();
    let file = password_file(dir.path(), MASTER);
    let server = Logged::start(dir.path(), &["--vault-password-file", &file]);
    assert_eq!(call(dir.path(), "vault.state", "{}")["state"], "open");
    let log = server.log();
    assert!(log.contains("the vault has no master password"), "{log}");
    assert!(!log.contains(MASTER), "{log}");
}
