//! Who can read a file on Windows.
//!
//! Windows has an access list where Unix has nine bits, and reading one takes
//! calls that this workspace does not make (they are `unsafe`). Windows brings
//! programs along that make them, and three of those are asked:
//!
//! 1. `icacls <file> /save <list>` writes the file's access list down in the
//!    notation Windows itself stores them in (SDDL). What it prints instead
//!    is no use: names in the language of the machine.
//! 2. `whoami /user` says which account the server runs as. Asked only when
//!    the list names somebody besides SYSTEM and the administrators.
//! 3. `Get-Acl` in PowerShell says who owns the file, which `icacls` does
//!    not. Asked only when there is still somebody left.
//!
//! **What is checked**: that the list lets in nobody but SYSTEM, the
//! administrators, the account the server runs as and the file's owner,
//! with whatever permission: somebody who may only change the list can give
//! himself the rest. **What is not**: who is an administrator, who may read
//! files for a backup, and who can reach the disk another way.
//!
//! An answer that cannot be read is a refusal. The person gets the command
//! that closes the file; after it the first question is enough.

use std::path::Path;

/// The well-known accounts a list is written with, by the two letters SDDL
/// shortens them to, and what a person calls them.
const WELL_KNOWN: &[(&str, &str, &str)] = &[
    ("SY", "S-1-5-18", "SYSTEM"),
    ("BA", "S-1-5-32-544", "the administrators"),
    ("LS", "S-1-5-19", "Local Service"),
    ("NS", "S-1-5-20", "Network Service"),
    ("OW", "S-1-3-4", "the owner"),
    ("CO", "S-1-3-0", "whoever creates a file"),
    ("WD", "S-1-1-0", "Everyone"),
    ("AN", "S-1-5-7", "anybody without a login"),
    ("AU", "S-1-5-11", "everybody with a login"),
    ("IU", "S-1-5-4", "everybody at this machine"),
    ("NU", "S-1-5-2", "everybody over the network"),
    ("BU", "S-1-5-32-545", "the users of this machine"),
    ("PU", "S-1-5-32-547", "the power users"),
    ("BG", "S-1-5-32-546", "the guests"),
    ("BO", "S-1-5-32-551", "the backup operators"),
    ("AC", "S-1-15-2-1", "every app package"),
];

/// Who may read any file here anyway.
const SYSTEM: &str = "S-1-5-18";
const ADMINISTRATORS: &str = "S-1-5-32-544";
/// Stands in a list for whoever owns the file.
const OWNER: &str = "S-1-3-4";
/// The administrator every Windows has. SDDL writes the account of this
/// machine as `LA`, everything else writes a SID that ends like this.
const LOCAL_ADMINISTRATOR: &str = "LA";
const LOCAL_ADMINISTRATOR_ENDS: &str = "-500";

/// The full SID of a well-known account, or the text as it was.
fn sid(text: &str) -> &str {
    WELL_KNOWN
        .iter()
        .find(|(short, ..)| *short == text)
        .map_or(text, |(_, sid, _)| *sid)
}

/// The SID, with the name a person knows when there is one.
fn told(account: &str) -> String {
    match WELL_KNOWN.iter().find(|(_, sid, _)| *sid == account) {
        Some((_, sid, name)) => format!("{name} ({sid})"),
        None if account == LOCAL_ADMINISTRATOR => "the local Administrator".to_string(),
        None => account.to_string(),
    }
}

/// Whether two accounts are one, written in either way.
fn same(one: &str, other: &str) -> bool {
    let is_local_administrator = |account: &str| {
        account == LOCAL_ADMINISTRATOR
            || (account.starts_with("S-1-5-21-") && account.ends_with(LOCAL_ADMINISTRATOR_ENDS))
    };
    one == other
        || (one == LOCAL_ADMINISTRATOR && is_local_administrator(other))
        || (other == LOCAL_ADMINISTRATOR && is_local_administrator(one))
}

/// Whether an account can read every file of the machine already.
fn is_above_every_list(account: &str) -> bool {
    [SYSTEM, ADMINISTRATORS, OWNER, LOCAL_ADMINISTRATOR].contains(&account)
}

/// Whom a file's access list lets in.
#[derive(Debug, PartialEq)]
enum LetIn {
    /// There is no list, and without one Windows keeps nobody out.
    Anybody,
    /// The SIDs named in it.
    These(Vec<String>),
}

/// Read an access list written as SDDL: `D:PAI(A;;FA;;;SY)(A;ID;FR;;;BU)`.
///
/// `None` for anything that is not understood to its end. A part passed over
/// could be the one that lets everybody in.
fn let_in(sddl: &str) -> Option<LetIn> {
    let mut rest = sddl.trim();
    // `O:…G:…` in front, when it is there. Neither can contain `D:`.
    if !rest.starts_with("D:") {
        rest = &rest[rest.find("D:")?..];
    }
    rest = &rest[2..];
    if rest.starts_with("NO_ACCESS_CONTROL") {
        return Some(LetIn::Anybody);
    }
    let first = rest.find('(').unwrap_or(rest.len());
    // Flags of the whole list: protected, inherited, asked to inherit.
    let mut flags = &rest[..first];
    while !flags.is_empty() {
        flags = ["AI", "AR", "P"]
            .iter()
            .find_map(|flag| flags.strip_prefix(flag))?;
    }
    rest = &rest[first..];
    let mut accounts = Vec::new();
    while let Some(entry) = rest.strip_prefix('(') {
        let end = closing(entry)?;
        let mut fields = entry[..end].splitn(7, ';');
        let kind = fields.next()?;
        let account = fields.nth(4).filter(|account| !account.is_empty())?;
        rest = &entry[end + 1..];
        // An entry that keeps somebody out lets nobody in. Every other kind
        // is taken to let in, known here or not.
        if !["D", "OD", "XD"].contains(&kind) {
            let account = sid(account).to_string();
            if !accounts.contains(&account) {
                accounts.push(account);
            }
        }
    }
    // What may still come is what is recorded, not who is let in.
    (rest.is_empty() || rest.starts_with("S:")).then_some(LetIn::These(accounts))
}

/// Where the bracket that is open at the start of `text` is closed. The
/// condition of a conditional entry has brackets of its own.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 1;
    for (at, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(at);
        }
    }
    None
}

/// The owner in an SDDL text that has one: `O:BAG:SYD:…`.
fn owner(sddl: &str) -> Option<String> {
    let rest = sddl.trim().strip_prefix("O:")?;
    let end = rest.find("G:").or_else(|| rest.find("D:"))?;
    (end > 0).then(|| sid(&rest[..end]).to_string())
}

/// The SID in what `whoami /user /fo csv /nh` prints: `"pc\ann","S-1-5-21-…"`.
/// The name may hold anything, a comma and a quotation mark included.
fn sid_of_user(printed: &str) -> Option<String> {
    let line = printed.lines().find(|line| !line.trim().is_empty())?;
    let sid = line.trim().rsplit(',').next()?.trim_matches('"');
    let is_one = sid.strip_prefix("S-1-").is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '-')
    });
    is_one.then(|| sid.to_string())
}

/// The access list out of the file `icacls /save` wrote: the file's name on
/// one line, its list on the next, in UTF-16.
fn list_in(saved: &[u8]) -> Option<String> {
    let saved = saved.strip_prefix(&[0xFF, 0xFE]).unwrap_or(saved);
    let (units, []) = saved.as_chunks::<2>() else {
        return None;
    };
    let text = String::from_utf16(
        &units
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect::<Vec<_>>(),
    )
    .ok()?;
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let (_name, list) = (lines.next()?, lines.next()?);
    // One file was asked about, so one is answered for.
    lines.next().is_none().then(|| list.trim().to_string())
}

/// The two commands that close the file to everybody but the administrators,
/// SYSTEM and the account the server runs as, to paste into a command prompt
/// or PowerShell.
///
/// The first takes off whatever somebody added to this file by hand. Taking
/// off the accounts found in its list instead would need each one's full SID,
/// and SDDL shortens those of a domain to two letters that only it knows.
fn repair(file: &Path, server: &str) -> [String; 2] {
    let file = file.display();
    let mut close =
        format!("icacls \"{file}\" /inheritance:r /grant:r *{SYSTEM}:F *{ADMINISTRATORS}:F");
    if ![SYSTEM, ADMINISTRATORS].contains(&server) {
        close.push_str(&format!(" *{server}:R"));
    }
    [format!("icacls \"{file}\" /reset"), close]
}

#[cfg(windows)]
pub(super) use ask::check;

#[cfg(windows)]
mod ask {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use anyhow::{Context, bail};
    use rand::TryRngCore;
    use rand::rngs::OsRng;

    use super::*;

    /// Refuse a file that somebody else can read. Otherwise say, in a few
    /// words for the log, what was looked at.
    pub(in crate::vault_password) fn check(file: &Path) -> anyhow::Result<String> {
        let name = file.display();
        let close_it = || match server() {
            Ok(server) => {
                let [reset, close] = repair(file, &server);
                format!("Close it with `{reset}` and then `{close}`")
            }
            Err(_) => format!("Look at it with `icacls \"{name}\"`"),
        };
        let unread = || {
            format!(
                "it could not be found out who else can read the vault password file `{name}`, so \
                 it is not used. {}",
                close_it()
            )
        };
        let list = saved_list(file).with_context(unread)?;
        let others = match let_in(&list) {
            None => {
                return Err(anyhow::anyhow!("its access list reads `{list}`").context(unread()));
            }
            Some(LetIn::Anybody) => bail!(
                "the vault password file `{name}` has no access list, so everybody can read it. \
                 Keep it on a disk that has them (NTFS)"
            ),
            Some(LetIn::These(accounts)) => accounts
                .into_iter()
                .filter(|account| !is_above_every_list(account))
                .collect::<Vec<_>>(),
        };
        if others.is_empty() {
            return Ok("its access list names only the administrators and SYSTEM".to_string());
        }
        let server = server().with_context(unread)?;
        let mut others: Vec<String> = others
            .into_iter()
            .filter(|account| !same(account, &server))
            .collect();
        if others.is_empty() {
            return Ok(
                "its access list names only this account, the administrators and SYSTEM"
                    .to_string(),
            );
        }
        // Somebody whom only owning the file can excuse. An owner that
        // cannot be found out excuses nobody.
        if let Some(owner) = owner_of(file) {
            others.retain(|account| !same(account, &owner));
        }
        if others.is_empty() {
            return Ok(
                "its access list names only its owner, this account, the administrators and \
                       SYSTEM"
                    .to_string(),
            );
        }
        bail!(
            "the vault password file `{name}` can be read by others: its access list names {}. {}, \
             and change the master password if somebody may have read it",
            others
                .iter()
                .map(|account| told(account))
                .collect::<Vec<_>>()
                .join(", "),
            close_it()
        )
    }

    /// A program that comes with Windows, by its full path: found by name, it
    /// could be one that somebody put beside this server.
    fn windows(program: &str) -> Command {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut command = Command::new(PathBuf::from(root).join("System32").join(program));
        command.stdin(Stdio::null());
        command
    }

    fn answer(command: &mut Command) -> anyhow::Result<String> {
        let program = command.get_program().to_string_lossy().to_string();
        let output = command
            .output()
            .with_context(|| format!("`{program}` could not be run"))?;
        if !output.status.success() {
            // What it printed is in the machine's language and the console's
            // old character set; its number says as much.
            bail!("`{program}` ended with {}", output.status);
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn saved_list(file: &Path) -> anyhow::Result<String> {
        let mut unique = [0u8; 8];
        OsRng
            .try_fill_bytes(&mut unique)
            .context("the operating system has no random numbers")?;
        // It holds the list, not the password.
        let saved = std::env::temp_dir().join(format!("nocturne-{}.acl", hex::encode(unique)));
        let asked = answer(windows("icacls.exe").arg(file).arg("/save").arg(&saved));
        let bytes = std::fs::read(&saved);
        let _ = std::fs::remove_file(&saved);
        asked?;
        let bytes = bytes.context("`icacls` wrote no access list")?;
        list_in(&bytes).context("the answer of `icacls` cannot be read")
    }

    /// The account this process runs as.
    fn server() -> anyhow::Result<String> {
        let printed = answer(windows("whoami.exe").args(["/user", "/fo", "csv", "/nh"]))?;
        sid_of_user(&printed).context("the answer of `whoami` cannot be read")
    }

    fn owner_of(file: &Path) -> Option<String> {
        // The path goes in beside the command, not in it: it may hold a
        // quotation mark.
        let printed = answer(
            windows("WindowsPowerShell\\v1.0\\powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command"])
                .arg("(Get-Acl -LiteralPath $env:NOCTURNE_LOOK_AT).Sddl")
                .env("NOCTURNE_LOOK_AT", file),
        );
        match printed {
            Ok(printed) => owner(&printed),
            Err(err) => {
                tracing::debug!("who owns the vault password file is not known: {err:#}");
                None
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::vault_password::Password;

        fn icacls(arguments: &[&str]) {
            let printed = answer(windows("icacls.exe").args(arguments));
            assert!(printed.is_ok(), "icacls {arguments:?}: {printed:?}");
        }

        /// Type a command into a command prompt, as it stands.
        fn typed(command: &str) {
            use std::os::windows::process::CommandExt;
            let ended = windows("cmd.exe")
                .raw_arg(format!("/D /S /C \"{command}\""))
                .output()
                .unwrap();
            assert!(ended.status.success(), "{command}: {ended:?}");
        }

        /// A file only this account, the administrators and SYSTEM are
        /// named on, whatever the machine's folder for such files lets in.
        fn closed(dir: &Path) -> PathBuf {
            let file = dir.join("vault password.txt");
            std::fs::write(&file, "correct horse\r\n").unwrap();
            for command in repair(&file, &server().unwrap()) {
                typed(&command);
            }
            file
        }

        #[test]
        fn a_file_for_this_account_alone_is_read() {
            let dir = tempfile::tempdir().unwrap();
            let password = Password::read(&closed(dir.path())).unwrap();
            assert_eq!(password.text, "correct horse");
            assert!(
                password.checked().starts_with("its access list names only"),
                "{}",
                password.checked()
            );
        }

        #[test]
        fn a_file_everybody_can_read_is_refused_and_the_commands_named_repair_it() {
            let dir = tempfile::tempdir().unwrap();
            let file = closed(dir.path());
            let path = file.display().to_string();
            icacls(&[&path, "/grant", "*S-1-1-0:R", "*S-1-5-32-545:R"]);
            let said = format!("{:#}", Password::read(&file).unwrap_err());
            for named in [
                "Everyone (S-1-1-0)",
                "the users of this machine (S-1-5-32-545)",
            ] {
                assert!(said.contains(named), "{said}");
            }
            assert!(!said.contains("horse"), "{said}");

            // Typed as they stand in the refusal, by whoever reads it.
            let commands: Vec<&str> = said
                .split('`')
                .filter(|part| part.starts_with("icacls "))
                .collect();
            assert_eq!(commands.len(), 2, "{said}");
            for command in commands {
                typed(command);
            }
            assert_eq!(Password::read(&file).unwrap().text, "correct horse");
        }

        #[test]
        fn a_file_its_folder_opens_to_the_users_is_refused() {
            // What happens in `C:\ProgramData` or on a second disk: nobody
            // gave anybody anything, the folder did.
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().display().to_string();
            icacls(&[&folder, "/grant", "*S-1-5-32-545:(OI)(CI)(RX)"]);
            let file = dir.path().join("password.txt");
            std::fs::write(&file, "correct horse").unwrap();
            let said = format!("{:#}", Password::read(&file).unwrap_err());
            assert!(said.contains("the users of this machine"), "{said}");
        }

        #[test]
        fn an_account_that_owns_the_file_may_read_it_and_another_may_not() {
            let dir = tempfile::tempdir().unwrap();
            let file = closed(dir.path());
            let path = file.display().to_string();
            icacls(&[&path, "/grant", "*S-1-5-19:R"]);
            let said = format!("{:#}", Password::read(&file).unwrap_err());
            assert!(said.contains("Local Service (S-1-5-19)"), "{said}");
            // Handing a file over takes a right that only administrators
            // have. Without it there is nothing more to see here.
            let handed = answer(windows("icacls.exe").args([&path, "/setowner", "*S-1-5-19"]));
            if let Err(err) = handed {
                eprintln!("skipped: this account cannot hand a file over ({err:#})");
                return;
            }
            let password = Password::read(&file).unwrap();
            assert!(
                password.checked().contains("its owner"),
                "{}",
                password.checked()
            );
        }

        #[test]
        fn a_file_that_cannot_be_asked_about_is_refused() {
            let said = format!(
                "{:#}",
                check(Path::new("C:\\nobody\\has\\this.txt")).unwrap_err()
            );
            assert!(said.contains("could not be found out"), "{said}");
            assert!(said.contains("icacls"), "{said}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn these(accounts: &[&str]) -> Option<LetIn> {
        Some(LetIn::These(
            accounts.iter().map(|account| account.to_string()).collect(),
        ))
    }

    #[test]
    fn everybody_an_access_list_lets_in_is_found() {
        // A file in somebody's own folder, and the same in `C:\ProgramData`.
        assert_eq!(
            let_in("D:AI(A;ID;FA;;;SY)(A;ID;FA;;;BA)(A;ID;FA;;;S-1-5-21-1-2-3-1001)"),
            these(&["S-1-5-18", "S-1-5-32-544", "S-1-5-21-1-2-3-1001"])
        );
        assert_eq!(
            let_in("D:PAI(A;;FA;;;SY)(A;ID;0x1200a9;;;BU)(A;ID;FR;;;BU)"),
            these(&["S-1-5-18", "S-1-5-32-545"])
        );
        // Behind the owner and the group, and in front of what is recorded.
        assert_eq!(
            let_in("O:BAG:SYD:P(A;;FR;;;WD)S:AI(AU;SA;FA;;;WD)"),
            these(&["S-1-1-0"])
        );
        assert_eq!(let_in("D:P"), these(&[]), "an empty list lets nobody in");
        assert_eq!(let_in("D:NO_ACCESS_CONTROL"), Some(LetIn::Anybody));
    }

    #[test]
    fn an_entry_that_keeps_somebody_out_is_not_one_that_lets_them_in() {
        assert_eq!(
            let_in("D:(D;;FA;;;BU)(OD;;CR;ab;;WD)(A;;FA;;;SY)"),
            these(&["S-1-5-18"])
        );
    }

    #[test]
    fn a_conditional_entry_lets_in_whom_it_names() {
        assert_eq!(
            let_in(r#"D:(XA;;FR;;;AU;(@User.Title=="a;b" && (Member_of {SID(BA)})))(A;;FA;;;SY)"#),
            these(&["S-1-5-11", "S-1-5-18"])
        );
    }

    #[test]
    fn a_list_that_is_not_understood_to_its_end_is_not_one_that_lets_nobody_in() {
        for odd in [
            "",
            "no list",
            "O:BAG:SY",
            "D:(A;;FA;;;SY",
            "D:(A;;FA;;;)",
            "D:(A;;FA)",
            "D:XY(A;;FA;;;SY)",
            "D:(A;;FA;;;SY)and more",
        ] {
            assert_eq!(let_in(odd), None, "{odd}");
        }
    }

    #[test]
    fn who_owns_a_file_and_who_runs_the_server_are_read() {
        assert_eq!(
            owner("O:S-1-5-21-1-2-3-1001G:S-1-5-21-1-2-3-513D:(A;;FA;;;SY)").as_deref(),
            Some("S-1-5-21-1-2-3-1001")
        );
        assert_eq!(owner("O:BAG:BAD:P").as_deref(), Some("S-1-5-32-544"));
        assert_eq!(owner("O:LAD:P").as_deref(), Some("LA"));
        assert_eq!(owner("D:P"), None);

        assert_eq!(
            sid_of_user("\"desk-7\\ann\",\"S-1-5-21-1-2-3-1001\"\r\n").as_deref(),
            Some("S-1-5-21-1-2-3-1001")
        );
        assert_eq!(
            sid_of_user("\"nt-autorit\u{fffd}t\\system, ja\",\"S-1-5-18\"").as_deref(),
            Some("S-1-5-18")
        );
        for odd in [
            "",
            "\r\n",
            "ERROR",
            "\"ann\",\"S-1-\"",
            "\"ann\",\"S-1-5-x\"",
        ] {
            assert_eq!(sid_of_user(odd), None, "{odd}");
        }
    }

    #[test]
    fn the_local_administrator_is_the_same_account_in_either_notation() {
        assert!(same("LA", "S-1-5-21-1-2-3-500"));
        assert!(same("S-1-5-21-1-2-3-500", "LA"));
        assert!(!same("LA", "S-1-5-21-1-2-3-1500"));
        assert!(!same("S-1-5-21-1-2-3-500", "S-1-5-21-9-9-9-500"));
    }

    #[test]
    fn the_list_is_read_from_the_file_icacls_writes() {
        let written =
            |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
        let list = "D:AI(A;ID;FA;;;SY)";
        let plain = written(&format!("vault password.txt\r\n{list}\r\n"));
        assert_eq!(list_in(&plain).as_deref(), Some(list));
        let marked = [vec![0xFF, 0xFE], plain].concat();
        assert_eq!(list_in(&marked).as_deref(), Some(list));
        assert_eq!(list_in(b""), None);
        assert_eq!(list_in(&written("vault password.txt\r\n")), None);
        assert_eq!(list_in(b"odd"), None);
    }

    #[test]
    fn the_administrators_and_system_need_no_excuse_and_everybody_else_does() {
        for account in ["SY", "BA", "OW", "LA", "S-1-5-18", "S-1-5-32-544"] {
            assert!(is_above_every_list(sid(account)), "{account}");
        }
        for account in ["WD", "BU", "AU", "LS", "DA", "S-1-5-21-1-2-3-1001"] {
            assert!(!is_above_every_list(sid(account)), "{account}");
        }
        // Named so that somebody who has never seen a SID knows who it is.
        assert_eq!(told(sid("WD")), "Everyone (S-1-1-0)");
        assert_eq!(told(sid("LA")), "the local Administrator");
        assert_eq!(told("S-1-5-21-1-2-3-1001"), "S-1-5-21-1-2-3-1001");
    }

    #[test]
    fn the_commands_that_close_a_file_let_in_the_account_the_server_runs_as() {
        let file = Path::new("C:\\Program Data\\password.txt");
        assert_eq!(
            repair(file, "S-1-5-21-1-2-3-1001"),
            [
                "icacls \"C:\\Program Data\\password.txt\" /reset",
                "icacls \"C:\\Program Data\\password.txt\" /inheritance:r \
                 /grant:r *S-1-5-18:F *S-1-5-32-544:F *S-1-5-21-1-2-3-1001:R"
            ]
        );
        assert!(
            repair(file, SYSTEM)[1].ends_with("*S-1-5-18:F *S-1-5-32-544:F"),
            "a service that runs as SYSTEM is named once"
        );
    }
}
