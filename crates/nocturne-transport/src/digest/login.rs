//! A name and a password on their way to a device.

use std::fmt;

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
}

impl Login {
    /// Both are taken as they are: no sign is refused or altered. A space at
    /// the end of a password belongs to it.
    pub fn new(name: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            password: Zeroizing::new(password.into()),
        }
    }

    /// The name, for the place where a person sees which login is used.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn password(&self) -> &str {
        &self.password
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
