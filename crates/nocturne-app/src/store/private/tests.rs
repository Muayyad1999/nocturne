//! Who can read the database: its owner, and nobody else.
//!
//! The mode bits are asked of the files as SQLite and Nocturne left them,
//! whenever one of them is made: at the first start, when a log is made anew,
//! when an upgrade keeps a copy. On Windows the folder decides, so Windows is
//! asked what it gave them.

use crate::store::Store;

#[cfg(unix)]
mod unix {
    use super::*;
    use pretty_assertions::assert_eq;
    use std::collections::BTreeMap;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    const ALL: [&str; 3] = ["nocturne.db", "nocturne.db-shm", "nocturne.db-wal"];

    fn modes(dir: &Path) -> BTreeMap<String, u32> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let mode = std::fs::metadata(entry.path()).unwrap().permissions();
                let name = entry.file_name().to_string_lossy().into_owned();
                (name, mode.mode() & 0o777)
            })
            .collect()
    }

    fn private(names: &[&str]) -> BTreeMap<String, u32> {
        names.iter().map(|name| (name.to_string(), 0o600)).collect()
    }

    fn open_to_all(path: &Path) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    #[test]
    fn a_new_database_and_what_sqlite_keeps_beside_it_are_their_owners_alone() {
        let dir = tempfile::tempdir().unwrap();
        // With a umask that hides everything by itself the rest shows nothing.
        let probe = dir.path().join("probe");
        std::fs::write(&probe, b"").unwrap();
        assert_ne!(modes(dir.path())["probe"] & 0o044, 0, "a strict umask");
        std::fs::remove_file(&probe).unwrap();

        let store = Store::open(&dir.path().join("nocturne.db")).unwrap();
        store.kv_set("a", &1).unwrap();
        assert_eq!(modes(dir.path()), private(&ALL));
    }

    #[test]
    fn a_database_everybody_could_read_is_closed_to_them_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("nocturne.db")).unwrap();
        store.kv_set("a", &1).unwrap();
        // What a process that was killed leaves, as earlier versions made it:
        // the log still there, and every file readable by all.
        let left = tempfile::tempdir().unwrap();
        for name in ALL {
            let to = left.path().join(name);
            std::fs::copy(dir.path().join(name), &to).unwrap();
            open_to_all(&to);
        }
        for name in [
            "nocturne.db.schema-1",
            "nocturne.db.schema-1.partial",
            "notes.txt",
        ] {
            std::fs::write(left.path().join(name), b"x").unwrap();
            open_to_all(&left.path().join(name));
        }
        // Another program's file, behind a link with one of our names.
        let elsewhere = tempfile::tempdir().unwrap();
        let not_ours = elsewhere.path().join("not-ours");
        std::fs::write(&not_ours, b"x").unwrap();
        open_to_all(&not_ours);
        symlink(&not_ours, left.path().join("nocturne.db.schema-9")).unwrap();

        let store = Store::open(&left.path().join("nocturne.db")).unwrap();
        assert_eq!(store.kv_get::<i32>("a").unwrap(), Some(1));
        let mut wanted = private(&ALL);
        wanted.extend(private(&[
            "nocturne.db.schema-1",
            "nocturne.db.schema-1.partial",
        ]));
        // What is not the database's stays as it was.
        wanted.insert("notes.txt".into(), 0o644);
        wanted.insert("nocturne.db.schema-9".into(), 0o644);
        assert_eq!(modes(left.path()), wanted);
    }

    #[test]
    fn a_log_sqlite_makes_anew_is_private_as_well() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nocturne.db");
        // Closed in order SQLite takes its log away; opened, it makes one.
        drop(Store::open(&path).unwrap());
        assert_eq!(modes(dir.path()), private(&["nocturne.db"]));
        let store = Store::open(&path).unwrap();
        store.kv_set("a", &1).unwrap();
        assert_eq!(modes(dir.path()), private(&ALL));
    }

    #[test]
    fn a_database_behind_a_link_is_closed_where_it_lies() {
        let (dir, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let itself = disk.path().join("data.db");
        drop(Store::open(&itself).unwrap());
        // As it lay there after a crash, log and all.
        for name in ["data.db", "data.db-wal"] {
            let file = disk.path().join(name);
            if !file.exists() {
                std::fs::write(&file, b"").unwrap();
            }
            open_to_all(&file);
        }
        let link = dir.path().join("nocturne.db");
        symlink(&itself, &link).unwrap();
        // The copy of an upgrade lies beside the link, not beside the file.
        let copy = dir.path().join("nocturne.db.schema-1");
        std::fs::write(&copy, b"x").unwrap();
        open_to_all(&copy);
        let store = Store::open(&link).unwrap();
        store.kv_set("a", &1).unwrap();
        let all = ["data.db", "data.db-shm", "data.db-wal"];
        assert_eq!(modes(disk.path()), private(&all));
        let beside_the_link = ["nocturne.db", "nocturne.db.schema-1"];
        assert_eq!(modes(dir.path()), private(&beside_the_link));
    }

    #[test]
    fn a_folder_where_the_database_belongs_is_left_alone_and_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nocturne.db");
        std::fs::create_dir(&path).unwrap();
        let before = modes(dir.path());
        let refused = Store::open(&path).err().expect("no database there");
        assert!(!refused.message.is_empty());
        assert_eq!(modes(dir.path()), before);
    }
}

/// Nothing is built for Windows, because the folder of the person's profile
/// does it. Here that is not only said: the files are made where a person's
/// data lies, and the access list Windows gave each of them is read.
#[cfg(windows)]
mod windows {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    /// Who an access list can name without naming a person: everyone, all
    /// users, whoever is signed in, sits at the machine or comes over the
    /// network, guests, the anonymous, every packaged application.
    const ANYBODY: [&str; 8] = ["WD", "BU", "AU", "IU", "NU", "BG", "AN", "AC"];

    /// The access list of a file in the notation that is the same in every
    /// language of Windows (SDDL).
    fn access_list(file: &Path) -> String {
        let told = tempfile::tempdir().unwrap();
        let to = told.path().join("acl.txt");
        let asked = Command::new("icacls")
            .arg(file)
            .arg("/save")
            .arg(&to)
            .output()
            .expect("icacls runs");
        assert!(asked.status.success(), "{asked:?}");
        let units: Vec<u16> = std::fs::read(&to)
            .unwrap()
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let text = String::from_utf16(&units).expect("UTF-16");
        let list = text.lines().find(|line| line.contains("D:"));
        list.unwrap_or_else(|| panic!("no list in {text:?}"))
            .to_string()
    }

    fn open_to(list: &str) -> Vec<&'static str> {
        ANYBODY
            .into_iter()
            .filter(|who| list.contains(&format!(";;;{who})")))
            .collect()
    }

    /// The access lists of a database made in the folder Windows calls `place`.
    fn made_in(place: &str) -> Vec<String> {
        let base = std::env::var_os(place).expect("Windows names the folder");
        let dir = tempfile::Builder::new()
            .prefix("nocturne-test-")
            .tempdir_in(base)
            .expect("a folder in it");
        let store = Store::open(&dir.path().join("nocturne.db")).unwrap();
        store.kv_set("a", &1).unwrap();
        ["nocturne.db", "nocturne.db-wal", "nocturne.db-shm"]
            .map(|name| access_list(&dir.path().join(name)))
            .to_vec()
    }

    #[test]
    fn the_folder_of_the_profile_keeps_other_users_from_the_database() {
        for place in ["APPDATA", "LOCALAPPDATA"] {
            for list in made_in(place) {
                assert!(list.contains("(A;"), "somebody may read it: {list}");
                assert!(open_to(&list).is_empty(), "in {place}: {list}");
            }
        }
        // The same look finds everybody where everybody may look.
        for list in made_in("PUBLIC") {
            assert!(!open_to(&list).is_empty(), "in PUBLIC: {list}");
        }
    }
}
