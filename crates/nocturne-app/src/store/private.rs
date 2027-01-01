//! The database's files are their owner's alone.
//!
//! What the vault keeps is encrypted in the database; nearly everything else
//! in it is not (`docs/ARCHITECTURE.md`, "What is encrypted and what is not"):
//! configurations and the answers of devices stand there as the devices gave
//! them, passwords and communities included. So on Unix each file of it has
//! no right for anybody but its owner, whatever the umask is and whoever may
//! look into the folder.
//!
//! SQLite makes `-wal`, `-shm` and `-journal` with the mode the database file
//! has at that moment (`findCreateFileMode` in its `os_unix.c`), every time it
//! makes them anew. So it is enough that the database file is private before
//! SQLite opens it, and that files an earlier version left are made private
//! too.
//!
//! On Windows nothing is done here and nothing has to be: there are no mode
//! bits, a file takes the access list of its folder, and the data folder lies
//! in the profile of its user, which other users cannot read
//! (the tests ask Windows whether that is so).

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Make `path` as a new, empty file nobody else can read. Fails with
/// `AlreadyExists` rather than touch one that is there.
pub(super) fn create(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// See to it that the database `path` is private before SQLite opens it: made
/// so if there is none yet (to SQLite an empty file is a new database), and
/// otherwise every file of it that is there, the copies upgrades keep beside
/// it included.
///
/// A file that cannot be made is SQLite's to complain about, in the words it
/// always had for it.
pub(super) fn before_open(path: &Path) {
    if create(path).is_ok() {
        return;
    }
    restrict_all(path);
    // Through a link SQLite keeps `-wal` and `-shm` beside the file itself.
    if let Ok(itself) = std::fs::canonicalize(path) {
        restrict_all(&itself);
    }
}

#[cfg(unix)]
fn restrict_all(path: &Path) {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        only_its_owner(path);
        return;
    };
    let folder = super::folder_of(path);
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(err) => {
            // A folder can let its files be opened and not be listed.
            tracing::debug!(%err, folder = %folder.display(), "the data folder could not be listed");
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let file = path.with_file_name(format!("{name}{suffix}"));
                if file.exists() {
                    only_its_owner(&file);
                }
            }
            return;
        }
    };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(rest) = file.to_str().and_then(|file| file.strip_prefix(name)) else {
            continue;
        };
        let ours =
            matches!(rest, "" | "-wal" | "-shm" | "-journal") || rest.starts_with(".schema-");
        // A link somebody put there leads to a file that is none of ours. The
        // database itself may be one: its owner keeps it elsewhere.
        let leads_away = !rest.is_empty() && entry.file_type().is_ok_and(|kind| kind.is_symlink());
        if ours && !leads_away {
            only_its_owner(&entry.path());
        }
    }
}

/// Take every right of the group and of everybody else away from a file that
/// holds what devices said as they said it. Nothing to do on Windows, where
/// the folder decides.
///
/// A file somebody else owns, or a file system that knows no owners, refuses:
/// that is said in the log and does not keep Nocturne from starting, because
/// the person could do nothing about it from a program that will not open.
#[cfg(unix)]
pub fn only_its_owner(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let made = std::fs::metadata(path).and_then(|found| {
        let mode = found.permissions().mode();
        if mode & 0o077 == 0 || !found.is_file() {
            return Ok(false);
        }
        let private = std::fs::Permissions::from_mode(mode & 0o700);
        std::fs::set_permissions(path, private)?;
        // Some file systems take the order and do nothing.
        let now = std::fs::metadata(path)?.permissions().mode();
        if now & 0o077 == 0 {
            Ok(true)
        } else {
            Err(io::Error::other("the file system keeps no such rights"))
        }
    });
    match made {
        Ok(false) => {}
        Ok(true) => tracing::info!(
            file = %path.display(),
            "other users of this machine could read this file; now only its owner can"
        ),
        Err(err) => tracing::warn!(
            file = %path.display(), %err,
            "other users of this machine may be able to read this file, and it could not be changed; it holds what devices said, passwords included"
        ),
    }
}

#[cfg(not(unix))]
fn restrict_all(_path: &Path) {}

#[cfg(not(unix))]
pub fn only_its_owner(_path: &Path) {}

#[cfg(test)]
mod tests;
