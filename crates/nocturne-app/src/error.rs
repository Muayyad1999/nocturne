//! The one error type that crosses the RPC boundary.

use serde::Serialize;
use serde_json::{Value, json};

/// `details.reason` of what a locked vault refuses.
const VAULT_LOCKED: &str = "vault_locked";

/// An error as the UI sees it: a stable machine `code`, a message written for
/// the person at the keyboard, and optional structured details.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>) -> AppError {
        AppError {
            code,
            message: message.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> AppError {
        self.details = Some(details);
        self
    }

    /// The named thing does not exist.
    pub fn not_found(what: impl std::fmt::Display) -> AppError {
        AppError::new("not_found", format!("{what} was not found"))
    }

    /// The request itself is wrong; `message` says how to fix it.
    pub fn invalid(message: impl Into<String>) -> AppError {
        AppError::new("invalid", message)
    }

    /// The request clashes with existing state (duplicate name, stale version).
    pub fn conflict(message: impl Into<String>) -> AppError {
        AppError::new("conflict", message)
    }

    /// Something outside Nocturne is not answering (device, model endpoint).
    pub fn unavailable(message: impl Into<String>) -> AppError {
        AppError::new("unavailable", message)
    }

    pub fn timeout(message: impl Into<String>) -> AppError {
        AppError::new("timeout", message)
    }

    /// The vault is locked or a credential is missing.
    pub fn unauthorized(message: impl Into<String>) -> AppError {
        AppError::new("unauthorized", message)
    }

    /// The vault is locked, so a secret could not be read or written.
    ///
    /// The code is the one of every missing or refused credential, which a
    /// device's own "wrong password" has as well. `details.reason` tells the
    /// two apart, for whoever may try again once the vault is open and must
    /// not try a wrong password again.
    pub fn vault_locked() -> AppError {
        AppError::unauthorized(
            "the credential vault is locked; enter the master password to continue",
        )
        .with_details(json!({ "reason": VAULT_LOCKED }))
    }

    /// Whether this is [`vault_locked`](Self::vault_locked): nothing was
    /// tried, and it goes on once somebody has unlocked the vault.
    pub fn is_vault_locked(&self) -> bool {
        self.details
            .as_ref()
            .is_some_and(|details| details["reason"] == VAULT_LOCKED)
    }

    /// The action was refused by policy (read-only mode, protected device).
    pub fn forbidden(message: impl Into<String>) -> AppError {
        AppError::new("forbidden", message)
    }

    /// A bug or an unexpected failure inside Nocturne.
    pub fn internal(message: impl Into<String>) -> AppError {
        AppError::new("internal", message)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        AppError::internal(format!("database error: {err}"))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        AppError::internal(format!("could not encode or decode data: {err}"))
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::internal(format!("file error: {err}"))
    }
}

impl From<nocturne_drivers::session::DriverError> for AppError {
    fn from(err: nocturne_drivers::session::DriverError) -> Self {
        use nocturne_drivers::session::DriverError as E;
        let code = match &err {
            E::Timeout { .. } | E::Endless { .. } => "timeout",
            E::AuthFailed(_) | E::EnableFailed(_) => "unauthorized",
            E::Channel(_) | E::Closed { .. } | E::Ended(_) => "unavailable",
            E::Unsupported(_) => "invalid",
            E::ConfigModeFailed(_) | E::Parse { .. } | E::Rejected { .. } => "device_error",
            // Where it stands and what it is; the line itself may hold a secret.
            E::Untypable { index, problem } => {
                let mut details = serde_json::to_value(problem).unwrap_or_default();
                if let (Some(index), Some(details)) = (index, details.as_object_mut()) {
                    details.insert("index".into(), (*index).into());
                }
                return AppError::invalid(err.to_string()).with_details(details);
            }
        };
        AppError::new(code, err.to_string())
    }
}

impl From<nocturne_ai::AiError> for AppError {
    fn from(err: nocturne_ai::AiError) -> Self {
        use nocturne_ai::AiError as E;
        let code = match &err {
            E::Config(_) => "invalid",
            E::Timeout => "timeout",
            E::Cancelled => "cancelled",
            E::Api {
                status: 401 | 403, ..
            } => "unauthorized",
            _ => "unavailable",
        };
        AppError::new(code, err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_could_not_be_typed_is_the_callers_to_repair_and_says_where() {
        let problem = nocturne_drivers::typed::key_press("description x\u{15}y").unwrap();
        let err = AppError::from(nocturne_drivers::session::DriverError::Untypable {
            index: Some(1),
            problem: Box::new(problem),
        });
        assert_eq!(err.code, "invalid");
        let details = err.details.unwrap();
        assert_eq!(details["index"], 1);
        assert_eq!(details["letter"], 14);
        assert_eq!(details["character"], "^U");
    }
}
