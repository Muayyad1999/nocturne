//! A name and a password on their way to a device.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use zeroize::Zeroizing;

/// A name and a password as a person gave them, or as they lie in the vault.
///
/// It prints as the word `Login` and nothing else, and what it held is
/// overwritten when it is dropped: a login travels through sessions, errors
/// and log lines written by people who do not think of it.
#[derive(Clone)]
pub struct Login {
    name: String,
    password: Zeroizing<String>,
    /// The only realm it is given to, where that is known.
    only_for: Option<String>,
    /// Shared by every copy.
    used: Arc<AtomicBool>,
}

impl Login {
    /// Both are taken as they are: no sign is refused or altered. A space at
    /// the end of a password belongs to it.
    pub fn new(name: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            password: Zeroizing::new(password.into()),
            only_for: None,
            used: Arc::default(),
        }
    }

    /// The same login, for a device that is known by its realm: to anybody
    /// who names another it is not given ([`Refusal::OtherRealm`]). An address
    /// can pass to another device, and a login that is offered to a stranger
    /// counts there as a wrong try.
    ///
    /// [`Refusal::OtherRealm`]: super::Refusal::OtherRealm
    #[must_use]
    pub fn only_for(mut self, realm: impl Into<String>) -> Self {
        self.only_for = Some(realm.into());
        self
    }

    /// Whether an answer was ever made with it, or with a copy of it. Whoever
    /// counts the tries of a device asks this after a connection that broke:
    /// while it is `false`, the device cannot have counted one.
    pub fn was_used(&self) -> bool {
        self.used.load(Ordering::Acquire)
    }

    /// The same login, of which nobody knows yet that it was used.
    #[must_use]
    pub fn unused(&self) -> Self {
        Self {
            used: Arc::default(),
            ..self.clone()
        }
    }

    /// The name, for the place where a person sees which login is used.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The password, for an answer that goes out. Whoever takes it out has
    /// used the login.
    pub(super) fn password(&self) -> &str {
        self.used.store(true, Ordering::Release);
        &self.password
    }

    pub(super) fn is_for(&self, realm: &str) -> bool {
        self.only_for.as_deref().is_none_or(|only| only == realm)
    }
}

impl fmt::Debug for Login {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Login")
    }
}

/// The value of an `Authorization` line, ready to be written.
///
/// It prints as the word `Authorization`: with Basic it is the password in
/// another spelling, and with Digest something a password can be guessed
/// from.
pub struct Authorization(Zeroizing<Vec<u8>>);

impl Authorization {
    pub(super) fn new(value: Vec<u8>) -> Self {
        Self(Zeroizing::new(value))
    }

    /// What stands after `Authorization: `. Never put it into a message.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Authorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Authorization")
    }
}
