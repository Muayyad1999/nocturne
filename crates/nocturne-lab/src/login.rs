//! The login of a designed lab.
//!
//! The configurations of a design ask for a login, and its passwords are
//! placeholders: whoever deploys the design puts his own in their place. A lab
//! made of it has devices to log in to now. Left with the placeholders they
//! would all have a password that is printed in the design's own document, and
//! nobody would find them ready to work with. So the lab gets a password of
//! its own: random, kept in the vault as a credential its devices use, and in
//! the lab's configurations only as the hash a device stores. It is handed out
//! once, to whoever asks for it while the lab is made, and it goes with the
//! lab.

use std::collections::BTreeMap;

use nocturne_app::credentials::{self, CredentialInput};
use nocturne_app::model::Credential;
use nocturne_app::model::collections::CREDENTIALS;
use nocturne_app::util::random_bytes;
use nocturne_app::{App, AppError, AppResult};
use nocturne_netsim::{Lab, LabSpec, NodeSpec};

use crate::model::{self, LabLogin, LabRecord, LoginView};

/// What every placeholder of a design's configurations begins with.
const PLACEHOLDER: &str = "CHANGEME-";

/// A login that has just been made. The password is nowhere else but in the
/// vault: whoever holds this hands it on once, or drops it.
pub struct Made {
    pub login: LabLogin,
    pub password: String,
}

/// 32 characters, so that a random byte picks one evenly. Without `l` and `o`,
/// which are read as a one and a nought, and without those two.
const ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// Sixteen characters in groups of four, `k7mq-x2vd-9hsp-w4rt`: 80 random bits
/// that can be read from one screen and typed into another.
fn password() -> String {
    let mut bytes = [0_u8; 16];
    random_bytes(&mut bytes);
    let characters: Vec<u8> = bytes
        .iter()
        .map(|byte| ALPHABET[usize::from(byte % 32)])
        .collect();
    characters
        .chunks(4)
        .map(|group| String::from_utf8_lossy(group).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

/// The words of a line that sets a login with a placeholder for its password,
/// without the password: `enable secret`, `username netadmin privilege 15
/// secret`. Other placeholders (an SNMP community) are none of a login.
fn asks_for_login(line: &str) -> Option<Vec<&str>> {
    let mut words: Vec<&str> = line.split_whitespace().collect();
    words.pop().filter(|last| last.starts_with(PLACEHOLDER))?;
    match words.as_slice() {
        ["enable", "secret" | "password"] | ["username", _, .., "secret" | "password"] => {
            Some(words)
        }
        _ => None,
    }
}

/// Give the network devices of a designed lab a login of their own and keep it
/// in the vault; `None` when their configurations have no placeholder for one.
/// Refused before anything is made when the vault is locked.
pub fn make(app: &App, spec: &mut LabSpec) -> AppResult<Option<Made>> {
    let lines: Vec<&str> = spec
        .nodes
        .iter()
        .filter_map(|node| node.startup_config.as_deref())
        .flat_map(str::lines)
        .collect();
    let asked: Vec<Vec<&str>> = lines.into_iter().filter_map(asks_for_login).collect();
    let Some(username) = asked.iter().find_map(|words| match words.as_slice() {
        ["username", name, ..] => Some(name.to_string()),
        _ => None,
    }) else {
        return Ok(None);
    };
    let password = password();
    let stored = stored_lines(&asked, &password)?;
    for node in &mut spec.nodes {
        if let Some(config) = &mut node.startup_config {
            *config = put_in(config, &stored);
        }
    }
    let credential = credentials::create(
        app,
        CredentialInput {
            name: Some(free_name(app, &credential_name(&spec.name))?),
            username: Some(username.clone()),
            password: Some(password.clone()),
            enable_secret: Some(password.clone()),
            notes: Some(format!(
                "Made for the lab `{}`: the login of its simulated devices.",
                spec.name
            )),
            ..CredentialInput::default()
        },
    )?;
    Ok(Some(Made {
        login: LabLogin {
            credential_id: credential.id,
            username,
        },
        password,
    }))
}

/// How a device writes these lines down once they are typed with `password`,
/// each by the words that begin it: with the hash, never the password. Asked
/// of a simulated device, which is what will read them.
fn stored_lines(asked: &[Vec<&str>], password: &str) -> AppResult<BTreeMap<String, String>> {
    let typed: Vec<String> = asked
        .iter()
        .map(|words| format!("{} {password}", words.join(" ")))
        .collect();
    let mut sim = Lab::from_spec(&LabSpec {
        nodes: vec![NodeSpec {
            name: "login".into(),
            model: "router".into(),
            ..NodeSpec::default()
        }],
        ..LabSpec::default()
    })
    .map_err(model::sim_error)?;
    let device = sim
        .node_by_name("login")
        .ok_or_else(|| AppError::internal("the simulator lost a device"))?;
    sim.configure(device, &typed).map_err(model::sim_error)?;
    let written = sim.running_config(device).map_err(model::sim_error)?;
    let mut stored = BTreeMap::new();
    for words in asked {
        let begins = format!("{} ", words.join(" "));
        let line = written
            .lines()
            .find(|line| line.starts_with(&begins) && !line.contains(password))
            // Nothing is quoted: the line has the password in it.
            .ok_or_else(|| {
                AppError::internal(format!(
                    "a simulated device did not take the line `{}…`",
                    begins.trim_end()
                ))
            })?;
        stored.insert(words.join(" "), line.to_string());
    }
    Ok(stored)
}

/// `config` with the stored lines where its placeholders were.
fn put_in(config: &str, stored: &BTreeMap<String, String>) -> String {
    let mut text = String::with_capacity(config.len() + 64);
    for line in config.lines() {
        let line = asks_for_login(line)
            .and_then(|words| stored.get(&words.join(" ")))
            .map_or(line, String::as_str);
        text.push_str(line);
        text.push('\n');
    }
    text
}

fn credential_name(lab: &str) -> String {
    format!("Lab: {lab}")
}

/// This name, or it with a number behind it when the vault already has one.
fn free_name(app: &App, wanted: &str) -> AppResult<String> {
    let taken: Vec<String> = credentials::list(app)?
        .into_iter()
        .map(|credential| credential.name.to_lowercase())
        .collect();
    let free = |name: &String| !taken.contains(&name.to_lowercase());
    std::iter::once(wanted.to_string())
        .chain((2..1_000).map(|n| format!("{wanted} {n}")))
        .find(free)
        .ok_or_else(|| {
            AppError::conflict(format!("too many credentials are called `{wanted}`"))
        })
}

fn credential_of(app: &App, record: &LabRecord) -> AppResult<Option<Credential>> {
    match &record.login {
        Some(login) => app.store().get(CREDENTIALS, &login.credential_id),
        None => Ok(None),
    }
}

/// The lab's login for a screen; `None` when it has none, or its credential
/// was deleted since.
pub fn view(app: &App, record: &LabRecord) -> AppResult<Option<LoginView>> {
    Ok(credential_of(app, record)?.map(|credential| LoginView {
        credential_id: credential.id,
        credential: credential.name,
        username: credential.username,
    }))
}

/// Call the credential after the lab again when the lab got another name,
/// unless somebody has given the credential a name of its own.
pub fn follow_the_name(app: &App, record: &LabRecord, before: &str) -> AppResult<()> {
    if record.name() == before {
        return Ok(());
    }
    let Some(credential) = credential_of(app, record)? else {
        return Ok(());
    };
    if credential.name != credential_name(before) {
        return Ok(());
    }
    let name = free_name(app, &credential_name(record.name()))?;
    credentials::update(
        app,
        &credential.id,
        CredentialInput {
            name: Some(name),
            ..CredentialInput::default()
        },
    )?;
    Ok(())
}

/// Delete the credential that was made for a lab which is gone; whether it
/// was. The vault keeps it while any device still uses it: a copy of the lab,
/// or one somebody gave it to.
pub fn forget(app: &App, record: &LabRecord) -> bool {
    let Ok(Some(credential)) = credential_of(app, record) else {
        return false;
    };
    credentials::delete(app, &credential.id).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_lines_of_a_login_are_filled_in() {
        assert_eq!(
            asks_for_login("enable secret CHANGEME-enable"),
            Some(vec!["enable", "secret"])
        );
        assert_eq!(
            asks_for_login("username netadmin privilege 15 secret CHANGEME-netadmin"),
            Some(vec!["username", "netadmin", "privilege", "15", "secret"])
        );
        for other in [
            "snmp-server community CHANGEME-snmp-ro",
            "enable secret 5 $1$abcd$0123456789012345678901",
            "username netadmin privilege 15 secret Other",
            "hostname SW1",
            "",
        ] {
            assert_eq!(asks_for_login(other), None, "{other}");
        }
    }

    #[test]
    fn a_password_is_random_and_can_be_typed() {
        let (one, other) = (password(), password());
        assert_ne!(one, other);
        assert_eq!(one.len(), 19, "{one}");
        assert!(
            one.split('-')
                .all(|group| group.len() == 4 && group.bytes().all(|c| ALPHABET.contains(&c))),
            "{one}"
        );
    }
}
