//! The master password a server is given at start (`--vault-password-file`).
//!
//! A vault with a master password is locked after every start, and a server
//! that nobody sits at would wait for the first person to open the interface:
//! until then it logs in to nothing, reads no SNMP and sends no notification.
//! With this option it reads the password from a file, the way systemd's
//! `LoadCredential=` hands one over.
//!
//! A file that somebody else can read is refused, because it would give away
//! every credential in the vault while looking as if they were protected. How
//! that is found out depends on the system, and what was looked at is said in
//! the log ([`Password::checked`]):
//!
//! * **Unix**: the permission bits of the opened file.
//! * **Windows** has no such bits but an access list, which this program can
//!   only read through what Windows brings along (no `unsafe`, no C): see
//!   [`access`]. A list that cannot be read is a refusal, not a shrug.
//!
//! Nothing here prints or logs what the file holds, an error included.

use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use nocturne_suite::App;
use serde_json::json;

#[cfg(any(windows, test))]
mod access;

/// Far more than a password, and far less than what a mistyped path could
/// make a server read.
const MAX_BYTES: u64 = 4096;

/// A master password read from a file.
pub struct Password {
    text: String,
    file: PathBuf,
    checked: String,
}

/// What it is, not what it holds: a struct like this ends up in a `{:?}`
/// sooner or later.
impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Password from `{}`", self.file.display())
    }
}

impl Password {
    /// Read the password in `file`: one line of text, in a file that nobody
    /// but its owner can read.
    pub fn read(file: &Path) -> anyhow::Result<Password> {
        let name = file.display();
        // Opening a named pipe waits for somebody to write into it, and by
        // now a request to stop is only noted: a server that could neither
        // start nor be stopped.
        if std::fs::metadata(file).is_ok_and(|about| !about.is_file()) {
            bail!("the vault password file `{name}` is not a file");
        }
        // Looked at and read through one handle, so that what was judged is
        // what was read.
        let mut opened = File::open(file)
            .with_context(|| format!("the vault password file `{name}` could not be opened"))?;
        let about = opened
            .metadata()
            .with_context(|| format!("the vault password file `{name}` could not be looked at"))?;
        if !about.is_file() {
            bail!("the vault password file `{name}` is not a file");
        }
        let checked = check(file, &about)?;
        let mut bytes = Vec::new();
        (&mut opened)
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .with_context(|| format!("the vault password file `{name}` could not be read"))?;
        if bytes.len() as u64 > MAX_BYTES {
            bail!("the vault password file `{name}` is far too long to be a password");
        }
        let text = the_line_in(&bytes)
            .with_context(|| format!("the vault password file `{name}` cannot be used"))?;
        Ok(Password {
            text,
            file: file.to_path_buf(),
            checked,
        })
    }

    /// What was looked at to find out who else can read the file.
    pub fn checked(&self) -> &str {
        &self.checked
    }

    /// Open the vault of `app` with it.
    ///
    /// A password that does not fit leaves the vault locked and the server
    /// running. Somebody has changed it since, most likely, in the interface;
    /// and the interface is where the right one can be entered. Ending here
    /// would take that away, and the monitoring of everything that needs no
    /// login with it.
    pub async fn unlock(self, app: &App) {
        let file = self.file.display().to_string();
        let state = match app.rpc("vault.state", json!({})).await {
            Ok(state) => state["state"].as_str().unwrap_or_default().to_string(),
            Err(err) => {
                tracing::error!(%file, "the vault could not be looked at: {}", err.message);
                return;
            }
        };
        if state == "open" {
            tracing::warn!(
                %file,
                "the vault has no master password, so --vault-password-file had nothing to do; \
                 set one under Settings → Security if this server should have one"
            );
            return;
        }
        match app
            .rpc("vault.unlock", json!({"password": self.text}))
            .await
        {
            Ok(_) => {
                app.audit(
                    "vault.password_file",
                    None,
                    "Unlocked the vault at start with the master password in a file",
                    json!({"file": file}),
                );
                tracing::info!(
                    %file,
                    checked = %self.checked,
                    "the vault was unlocked with the master password in this file"
                );
            }
            Err(err) => tracing::error!(
                %file,
                // Said whether there is one or not: what is in the file is
                // not for the log, and `echo password > file` at a command
                // prompt writes the space in front of the `>` too.
                "the master password in this file did not open the vault: {}. A space at either \
                 end of the line counts as part of it. The server runs with a locked vault until \
                 somebody enters the right one in the interface",
                err.message.trim_end_matches('.')
            ),
        }
    }
}

/// The one line of text in the file.
///
/// What Windows' own tools put around a line is taken off: Notepad can write
/// a byte order mark, and `"…" > file` in the PowerShell that Windows comes
/// with writes UTF-16. Everything else has to be exactly one line, because a
/// file with two is a file somebody expected to be read differently.
fn the_line_in(bytes: &[u8]) -> anyhow::Result<String> {
    const NOT_TEXT: &str = "it is not UTF-8 text";
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let (units, []) = rest.as_chunks::<2>() else {
            return None;
        };
        String::from_utf16(&units.iter().map(|pair| unit(*pair)).collect::<Vec<_>>()).ok()
    };
    let text = match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    };
    let Some(text) = text else { bail!(NOT_TEXT) };
    let line = text.strip_suffix('\n').unwrap_or(&text);
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.is_empty() {
        bail!("it is empty; it has to hold the master password on one line");
    }
    if line.contains(['\n', '\r']) {
        bail!("it holds more than one line; it has to hold the master password and nothing else");
    }
    Ok(line.to_string())
}

// ------------------------------------------------------ who else can read it

/// Refuse a file that somebody else can read. Otherwise say, in a few words
/// for the log, what was looked at.
#[cfg(unix)]
fn check(file: &Path, about: &std::fs::Metadata) -> anyhow::Result<String> {
    use std::os::unix::fs::PermissionsExt;
    let handed_over = std::env::var_os("CREDENTIALS_DIRECTORY")
        .is_some_and(|dir| lies_directly_in(file, Path::new(&dir)));
    permitted(file, about.permissions().mode() & 0o7777, handed_over)
}

#[cfg(unix)]
fn permitted(file: &Path, mode: u32, by_systemd: bool) -> anyhow::Result<String> {
    if mode & 0o077 == 0 {
        return Ok(format!("mode {mode:04o}"));
    }
    // systemd gives the file to root and lets the service's user in with an
    // access list. Unix shows how wide such a list is where the permissions
    // of the group stand, so the mode reads 0440 although no group may read
    // it. The directory is the service's alone (systemd.exec(5),
    // "Credentials"), and that is where the promise is.
    if by_systemd && mode & 0o037 == 0 {
        return Ok(format!(
            "mode {mode:04o}, in this service's credentials directory"
        ));
    }
    bail!(
        "the vault password file `{name}` is open to other users of this machine: its mode is \
         {mode:04o}, and only its owner may have access. Close it with `chmod 600 '{name}'`, and \
         change the master password if somebody may have read it",
        name = file.display()
    )
}

#[cfg(unix)]
fn lies_directly_in(file: &Path, dir: &Path) -> bool {
    let (Ok(file), Ok(dir)) = (file.canonicalize(), dir.canonicalize()) else {
        return false;
    };
    file.parent() == Some(&dir)
}

#[cfg(windows)]
fn check(file: &Path, _about: &std::fs::Metadata) -> anyhow::Result<String> {
    access::check(file)
}

/// No way to find out is known here, and that is what the log then says.
#[cfg(not(any(unix, windows)))]
fn check(_file: &Path, _about: &std::fs::Metadata) -> anyhow::Result<String> {
    Ok("NOT CHECKED who else can read it: this system is not known".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal<T: fmt::Debug>(result: anyhow::Result<T>) -> String {
        format!("{:#}", result.expect_err("has to be refused"))
    }

    #[test]
    fn the_line_is_read_however_windows_wrote_it() {
        let utf16 = |mark: [u8; 2], unit: fn(u16) -> [u8; 2]| {
            let mut bytes = mark.to_vec();
            bytes.extend("correct hörse\r\n".encode_utf16().flat_map(unit));
            bytes
        };
        for bytes in [
            b"correct h\xc3\xb6rse".to_vec(),
            b"correct h\xc3\xb6rse\n".to_vec(),
            b"correct h\xc3\xb6rse\r\n".to_vec(),
            b"\xEF\xBB\xBFcorrect h\xc3\xb6rse\r\n".to_vec(),
            utf16([0xFF, 0xFE], u16::to_le_bytes),
            utf16([0xFE, 0xFF], u16::to_be_bytes),
        ] {
            assert_eq!(the_line_in(&bytes).unwrap(), "correct hörse", "{bytes:?}");
        }
        // Spaces are part of a password; nobody but its owner knows better.
        assert_eq!(the_line_in(b" two words \n").unwrap(), " two words ");
    }

    #[test]
    fn a_file_that_holds_anything_else_is_refused_without_repeating_it() {
        for (bytes, why) in [
            (&b""[..], "it is empty"),
            (b"\n", "it is empty"),
            (b"secret one\nsecret two\n", "more than one line"),
            (b"secret one\n\n", "more than one line"),
            (b"secret \xff one", "not UTF-8 text"),
            (b"\xFF\xFEs", "not UTF-8 text"),
        ] {
            let said = refusal(the_line_in(bytes));
            assert!(said.contains(why), "{bytes:?}: {said}");
            assert!(!said.contains("secret"), "{said}");
        }
    }

    #[test]
    fn what_was_read_is_not_printed_by_accident() {
        let password = Password {
            text: "correct horse".into(),
            file: "/etc/nocturne/password".into(),
            checked: "mode 0600".into(),
        };
        let printed = format!("{password:?}");
        assert!(!printed.contains("horse"), "{printed}");
        assert!(printed.contains("/etc/nocturne/password"), "{printed}");
    }

    #[test]
    fn a_path_that_leads_nowhere_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("password");
        assert!(refusal(Password::read(&missing)).contains("could not be opened"));
        assert!(refusal(Password::read(&missing)).contains("password"));
        let said = refusal(Password::read(dir.path()));
        assert!(said.contains(&dir.path().display().to_string()), "{said}");
        assert!(said.contains("is not a file"), "{said}");
    }

    #[cfg(unix)]
    #[test]
    fn a_password_file_others_can_read_is_refused_and_its_mode_is_said() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("password");
        std::fs::write(&file, "correct horse\n").unwrap();
        for (mode, may) in [
            (0o600, true),
            (0o400, true),
            (0o644, false),
            (0o640, false),
            (0o604, false),
            (0o620, false),
        ] {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
            let read = Password::read(&file);
            if may {
                assert_eq!(read.unwrap().text, "correct horse");
            } else {
                let said = refusal(read);
                assert!(said.contains(&format!("{mode:04o}")), "{said}");
                assert!(said.contains("chmod 600"), "{said}");
                assert!(!said.contains("horse"), "{said}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_nobody_writes_into_is_refused_instead_of_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("password");
        let made = std::process::Command::new("mkfifo")
            .args(["-m", "600"])
            .arg(&pipe)
            .status();
        assert!(made.is_ok_and(|ended| ended.success()), "mkfifo is POSIX");
        // On a thread of its own, because a test that waits would never end.
        let (said, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || said.send(refusal(Password::read(&pipe))));
        let said = answer
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("it is refused, not waited for");
        assert!(said.contains("is not a file"), "{said}");
    }

    /// For a service with a user of its own, systemd leaves the file with
    /// root and an access list for that user, and the mode reads 0440.
    #[cfg(unix)]
    #[test]
    fn a_credential_from_systemd_is_taken_as_systemd_hands_it_over() {
        let file = Path::new("/run/credentials/nocturne.service/password");
        assert!(permitted(file, 0o400, true).is_ok());
        assert!(permitted(file, 0o440, true).is_ok());
        assert!(permitted(file, 0o440, false).is_err(), "anywhere else");
        assert!(permitted(file, 0o444, true).is_err());
        assert!(permitted(file, 0o460, true).is_err());

        let dir = tempfile::tempdir().unwrap();
        let handed = dir.path().join("password");
        std::fs::write(&handed, "x").unwrap();
        let below = dir.path().join("below");
        std::fs::create_dir(&below).unwrap();
        assert!(lies_directly_in(&handed, dir.path()));
        assert!(!lies_directly_in(&handed, &below));
        assert!(!lies_directly_in(&handed, Path::new("")));
    }
}
