//! Logins of a list that go to Credentials.
//!
//! Forty cameras with one password are one login and not forty. One that is
//! there already is used and not made again, so the same list can come every
//! week.

use std::collections::{BTreeMap, HashMap, HashSet};

use nocturne_app::vault::VaultState;
use nocturne_app::{App, AppResult, credentials};
use nocturne_cabling::read::{Held, Keep};
use nocturne_cabling::rules::listing;
use zeroize::Zeroizing;

/// So many names say whose login it is.
const NAMES: usize = 20;

/// One that will be made. Never printed: it has no `Debug`.
pub struct Login {
    username: String,
    password: Zeroizing<String>,
    /// The things it is for.
    of: Vec<String>,
}

/// The passwords there are, by the user name they go with.
pub struct There(HashMap<String, Vec<Zeroizing<String>>>);

impl There {
    /// None of them while the vault is locked: what is in it is not known.
    pub fn now(app: &App) -> AppResult<There> {
        let mut all: HashMap<String, Vec<Zeroizing<String>>> = HashMap::new();
        if app.vault().state() != VaultState::Locked {
            for credential in credentials::list(app)? {
                if !credential.has_password {
                    continue;
                }
                let secrets = credentials::resolve(app, &credential.id)?;
                if let Some(password) = secrets.password {
                    all.entry(credential.username).or_default().push(password);
                }
            }
        }
        Ok(There(all))
    }

    pub fn has(&self, username: &str, password: &str) -> bool {
        self.0
            .get(username)
            .is_some_and(|all| all.iter().any(|one| one.as_str() == password))
    }
}

/// The logins that a list brings and that are not there, each once.
pub fn new_ones(app: &App, held: &[(String, Held)]) -> AppResult<Vec<Login>> {
    let mut all: BTreeMap<(String, &str), Vec<String>> = BTreeMap::new();
    for (of, held) in held {
        if let Keep::Credentials { login } = &held.to {
            all.entry((login.clone().unwrap_or_default(), held.text.as_str()))
                .or_default()
                .push(of.clone());
        }
    }
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let there = There::now(app)?;
    Ok(all
        .into_iter()
        .filter(|((username, password), _)| !there.has(username, password))
        .map(|((username, password), of)| Login {
            username,
            password: Zeroizing::new(password.to_owned()),
            of,
        })
        .collect())
}

/// Make them, before the step is written. Answers with their ids, to take
/// them away again if it is not.
pub fn make(app: &App, logins: &[Login]) -> AppResult<Vec<String>> {
    let mut made = Vec::new();
    if logins.is_empty() {
        return Ok(made);
    }
    let mut names: HashSet<String> = credentials::list(app)?
        .into_iter()
        .map(|credential| credential.name.to_lowercase())
        .collect();
    for login in logins {
        let first = login.of.first().map_or("From a list", String::as_str);
        let called = match login.of.len() {
            0 | 1 => first.to_owned(),
            all => format!("{first} and {} more", all - 1),
        };
        let name = (1..)
            .map(|n| match n {
                1 => called.clone(),
                n => format!("{called} ({n})"),
            })
            .find(|name| !names.contains(&name.to_lowercase()))
            .unwrap_or_default();
        names.insert(name.to_lowercase());
        let input = credentials::CredentialInput {
            name: Some(name),
            username: Some(login.username.clone()),
            password: Some(login.password.to_string()),
            notes: Some(format!("From a list, for {}", listing(&login.of, NAMES))),
            ..credentials::CredentialInput::default()
        };
        match credentials::create(app, input) {
            Ok(credential) => made.push(credential.id),
            Err(err) => {
                unmake(app, &made);
                return Err(err);
            }
        }
    }
    Ok(made)
}

pub fn unmake(app: &App, made: &[String]) {
    for id in made {
        if let Err(err) = credentials::delete(app, id) {
            tracing::error!("a login that was made for a step that failed stays: {err}");
        }
    }
}
