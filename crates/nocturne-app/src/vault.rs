//! The credential vault.
//!
//! Every secret Nocturne keeps — device passwords, enable secrets, private
//! keys, SNMP communities, API keys — is encrypted with XChaCha20-Poly1305
//! under a random 256-bit data key before it touches the database. The secret's
//! id is bound in as associated data, so a ciphertext cannot be moved to
//! another record.
//!
//! The data key itself lives in `vault.key` next to the database, in one of
//! two forms:
//!
//! * **Unprotected** (the default): the key is stored as is, protected only by
//!   file permissions (0600 on Unix). This stops secrets leaking through a
//!   copied database or a backup of it, but not someone who can read both files.
//! * **Password-protected**: the key is wrapped with a key derived from a
//!   master password (Argon2id). The vault starts **locked** and nothing that
//!   needs a credential works until the password is entered.
//!
//! Work that runs by itself and finds the vault locked has not failed: nothing
//! was tried. It waits ([`Vault::opened`], or a look at [`Vault::is_locked`]
//! each time round) and goes on when somebody has unlocked the vault, without
//! a restart. The event `vault.changed` says the same to an interface, but a
//! reader of events that has fallen behind misses some, so nothing in the
//! engine may depend on that event alone.
//!
//! Secrets never leave this module except through [`Vault::get`], and callers
//! are expected to hand them straight to a transport, never to the UI, a log
//! or a model.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use argon2::Argon2;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::watch;
use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};
use crate::store::Store;
use crate::util::{now_ms, random_bytes};

mod attempts;
pub(crate) mod rpc;

use attempts::Attempts;

/// A secret of the vault's own, which says nothing: written when a key is made
/// for a database that already holds secrets ([`Vault::open`]), because that
/// key opens none of them and would be taken for another vault's.
const MADE_ANEW: &str = "vault:made_anew";

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
/// The shortest master password that can be set.
pub(crate) const MIN_PASSWORD: usize = 8;

#[derive(Clone, Serialize, Deserialize)]
struct KeyFile {
    version: u32,
    /// `plain` or `password`.
    mode: String,
    /// Base64 data key (plain mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    /// Argon2id salt (password mode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    salt: Option<String>,
    /// Data key wrapped under the password-derived key: nonce ‖ ciphertext.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wrapped: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultState {
    /// Usable; the key file is not password-protected.
    Open,
    /// Usable; a master password protects the key file.
    Unlocked,
    /// A master password is needed before any secret can be read or written.
    Locked,
}

/// Why a vault is locked that no master password would open as things are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultProblem {
    /// The `vault.key` found at start is the key of another vault.
    ForeignKey,
}

/// What the vault is, and since when.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultStatus {
    pub state: VaultState,
    /// What was wrong with the key file at start. Gone once it is opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<VaultProblem>,
    /// When it became so, in milliseconds since the epoch: the start of the
    /// application, until something changes it. Tells one locking from the
    /// next, for an interface that was asked not to mention this one again.
    pub since: i64,
}

/// Where the data key is kept between two starts.
enum KeyPlace {
    /// `vault.key`.
    File(PathBuf),
    /// Nowhere: an in-memory application ends with its process. It holds what
    /// the file would, so that such a vault can be locked and unlocked too.
    Memory(Mutex<Option<KeyFile>>),
}

pub struct Vault {
    store: Arc<Store>,
    place: KeyPlace,
    /// `None` while locked.
    key: RwLock<Option<Zeroizing<[u8; KEY_LEN]>>>,
    /// The state, for those who ask and those who wait for it to change.
    /// Changed only while `key` is held for writing, so the two agree.
    status: watch::Sender<VaultStatus>,
    attempts: Attempts,
}

impl Vault {
    /// Open the vault whose key file is `key_path`, creating a key on first run.
    ///
    /// A key file of another vault leaves it locked. What was saved with that
    /// key could not be read any more once the right file is back, and the
    /// file is left as it is, because it may be all there is of that vault.
    pub fn open(store: Arc<Store>, key_path: Option<&Path>) -> AppResult<Vault> {
        let status = |state| VaultStatus {
            state,
            problem: None,
            since: now_ms(),
        };
        let vault = Vault {
            store,
            place: match key_path {
                Some(path) => KeyPlace::File(path.to_path_buf()),
                None => KeyPlace::Memory(Mutex::new(None)),
            },
            key: RwLock::new(None),
            status: watch::Sender::new(status(VaultState::Locked)),
            attempts: Attempts::default(),
        };
        if let KeyPlace::File(path) = &vault.place {
            remove_leftover(path);
        }
        let key = match vault.read_key_file()? {
            None => {
                let mut key = Zeroizing::new([0u8; KEY_LEN]);
                random_bytes(key.as_mut());
                if !vault.store.secret_ids("")?.is_empty() {
                    tracing::warn!(
                        "there is no vault.key, so a new one is made; the secrets stored before cannot be read with it and have to be entered again"
                    );
                    // Before the file: cut short in between, the next start
                    // finds none and makes another.
                    vault.put_with(&key, MADE_ANEW, "")?;
                }
                vault.write_plain(&key)?;
                key
            }
            Some(file) if file.mode == "password" => return Ok(vault),
            Some(file) => {
                let key = plain_key(file)?;
                if !vault.fits(&key)? {
                    let refused = foreign_key();
                    tracing::error!("the vault stays locked: {}", refused.message);
                    vault.status.send_replace(VaultStatus {
                        problem: Some(VaultProblem::ForeignKey),
                        ..status(VaultState::Locked)
                    });
                    return Ok(vault);
                }
                key
            }
        };
        *vault.key.write() = Some(key);
        vault.status.send_replace(status(VaultState::Open));
        Ok(vault)
    }

    pub fn state(&self) -> VaultState {
        self.status().state
    }

    pub fn status(&self) -> VaultStatus {
        *self.status.borrow()
    }

    /// Whether no secret can be read or written until somebody has entered
    /// the master password.
    pub fn is_locked(&self) -> bool {
        self.state() == VaultState::Locked
    }

    /// Returns once the vault can be used: at once when it can be now. What
    /// a task that needs a secret awaits, instead of failing or giving up.
    pub async fn opened(&self) {
        let mut status = self.status.subscribe();
        // The other end is `self`, so it cannot be gone while this waits.
        let _ = status
            .wait_for(|status| status.state != VaultState::Locked)
            .await;
    }

    /// The gate every password passes that somebody tries on this vault.
    pub(crate) fn attempts(&self) -> &Attempts {
        &self.attempts
    }

    /// Put `key` in its place and say what the vault is now. Answers with what
    /// it was until then: that may not be what it was when the caller began,
    /// because a key derivation leaves others the time to lock it meanwhile.
    fn enter(&self, key: Option<Zeroizing<[u8; KEY_LEN]>>, state: VaultState) -> VaultState {
        self.enter_from(key, state, |_| true)
    }

    /// [`enter`](Self::enter), if `when` agrees to the state it is in. Nothing
    /// can change that state between the question and the answer.
    fn enter_from(
        &self,
        key: Option<Zeroizing<[u8; KEY_LEN]>>,
        state: VaultState,
        when: impl FnOnce(VaultState) -> bool,
    ) -> VaultState {
        let mut held = self.key.write();
        let before = self.state();
        if !when(before) {
            return before;
        }
        *held = key;
        self.status.send_if_modified(|status| {
            // A changed password leaves it as unlocked as it was.
            let changed = status.state != state;
            if changed {
                *status = VaultStatus {
                    state,
                    problem: None,
                    since: now_ms(),
                };
            }
            changed
        });
        before
    }

    /// Whether `key` is the key of this vault: whether it opens anything that
    /// is stored here. One secret is enough, and one that it does not open
    /// proves nothing: that may be damaged, or be left from before the vault
    /// was made anew. A vault with nothing in it takes any key.
    fn fits(&self, key: &[u8; KEY_LEN]) -> AppResult<bool> {
        let ids = self.store.secret_ids("")?;
        for id in &ids {
            if let Some((nonce, ciphertext)) = self.store.secret_get(id)?
                && decrypt(key, id, &nonce, &ciphertext).is_some()
            {
                return Ok(true);
            }
        }
        Ok(ids.iter().all(|id| id == MADE_ANEW))
    }

    /// `key`, if it [`fits`](Self::fits).
    fn fitting(&self, key: Zeroizing<[u8; KEY_LEN]>) -> AppResult<Zeroizing<[u8; KEY_LEN]>> {
        if self.fits(&key)? {
            Ok(key)
        } else {
            Err(foreign_key())
        }
    }

    /// Unlock a password-protected vault. Answers with the state it was in.
    /// The key file of another vault is refused, and changes nothing.
    ///
    /// Costs a key derivation, which is meant to be slow, and does not
    /// count or record anything: `vault.unlock` does, and is the way in.
    pub(crate) fn unlock(&self, password: &str) -> AppResult<VaultState> {
        let file = self.require_key_file()?;
        if file.mode == "password" {
            let key = self.fitting(unwrap_key(&file, password)?)?;
            return Ok(self.enter(Some(key), VaultState::Unlocked));
        }
        // Without a master password there is nothing to check. But a locked
        // vault had one: somebody who forgot it has put back a `vault.key`
        // from before it was set. The next start would take that file, so it
        // is taken now; an answer of "done" that leaves the vault locked
        // would be asked for the password again and again.
        let key = self.fitting(plain_key(file)?)?;
        Ok(self.enter_from(Some(key), VaultState::Open, |state| {
            state == VaultState::Locked
        }))
    }

    /// Forget the key until [`unlock`](Self::unlock) is called again. No-op
    /// for a vault without a master password (it could not be reopened).
    /// Answers with the state it was in.
    pub fn lock(&self) -> VaultState {
        // Looked at and locked in one step: a master password that is taken
        // away at this moment would leave a vault locked that has none.
        self.enter_from(None, VaultState::Locked, |state| state != VaultState::Open)
    }

    /// Set, change or (with `new: None`) remove the master password.
    ///
    /// Where there is one, `current` has to be it. Whoever knows it may do
    /// this on a locked vault as well — unlocking first would ask for the
    /// same password twice — and finds the vault usable afterwards.
    ///
    /// Like [`unlock`](Self::unlock), this counts and records nothing, and
    /// answers with the state the vault was in.
    pub(crate) fn set_password(
        &self,
        current: Option<&str>,
        new: Option<&str>,
    ) -> AppResult<VaultState> {
        let key = if self.state() == VaultState::Open {
            self.key()?
        } else {
            let current = current.ok_or_else(|| {
                AppError::invalid("the current master password is required")
                    .with_details(json!({"field": "current"}))
            })?;
            self.fitting(unwrap_key(&self.require_key_file()?, current)?)?
        };
        match new {
            Some(password) => {
                if password.chars().count() < MIN_PASSWORD {
                    return Err(too_short());
                }
                let mut salt = [0u8; 16];
                random_bytes(&mut salt);
                let kek = derive(password, &salt)?;
                let mut nonce = [0u8; NONCE_LEN];
                random_bytes(&mut nonce);
                let cipher = XChaCha20Poly1305::new_from_slice(kek.as_ref())
                    .map_err(|_| AppError::internal("bad key length"))?;
                let ciphertext = cipher
                    .encrypt(
                        &XNonce::from(nonce),
                        Payload {
                            msg: key.as_ref(),
                            aad: b"nocturne-vault-key",
                        },
                    )
                    .map_err(|_| AppError::internal("could not protect the vault key"))?;
                let mut wrapped = nonce.to_vec();
                wrapped.extend(ciphertext);
                self.write_key_file(&KeyFile {
                    version: 1,
                    mode: "password".into(),
                    key: None,
                    salt: Some(BASE64.encode(salt)),
                    wrapped: Some(BASE64.encode(wrapped)),
                })?;
                Ok(self.enter(Some(key), VaultState::Unlocked))
            }
            None => {
                self.write_plain(&key)?;
                Ok(self.enter(Some(key), VaultState::Open))
            }
        }
    }

    /// Store a secret (replacing any previous value under the same id).
    pub fn put(&self, id: &str, secret: &str) -> AppResult<()> {
        self.put_with(&*self.key()?, id, secret)
    }

    fn put_with(&self, key: &[u8; KEY_LEN], id: &str, secret: &str) -> AppResult<()> {
        let cipher = XChaCha20Poly1305::new_from_slice(key)
            .map_err(|_| AppError::internal("bad key length"))?;
        let mut nonce = [0u8; NONCE_LEN];
        random_bytes(&mut nonce);
        let ciphertext = cipher
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: secret.as_bytes(),
                    aad: id.as_bytes(),
                },
            )
            .map_err(|_| AppError::internal("could not encrypt the secret"))?;
        self.store.secret_put(id, &nonce, &ciphertext)
    }

    pub fn get(&self, id: &str) -> AppResult<Option<Zeroizing<String>>> {
        let Some((nonce, ciphertext)) = self.store.secret_get(id)? else {
            return Ok(None);
        };
        let key = self.key()?;
        let plaintext = decrypt(&key, id, &nonce, &ciphertext).ok_or_else(|| corrupt_secret(id))?;
        std::str::from_utf8(&plaintext)
            .map(|text| Some(Zeroizing::new(text.to_string())))
            .map_err(|_| corrupt_secret(id))
    }

    pub fn exists(&self, id: &str) -> AppResult<bool> {
        Ok(self.store.secret_get(id)?.is_some())
    }

    pub fn delete(&self, id: &str) -> AppResult<()> {
        self.store.secret_delete(id)
    }

    /// Delete every secret whose id starts with `prefix` (e.g. all parts of one credential).
    pub fn delete_prefix(&self, prefix: &str) -> AppResult<()> {
        for id in self.store.secret_ids(prefix)? {
            self.store.secret_delete(&id)?;
        }
        Ok(())
    }

    fn key(&self) -> AppResult<Zeroizing<[u8; KEY_LEN]>> {
        self.key.read().clone().ok_or_else(AppError::vault_locked)
    }

    fn read_key_file(&self) -> AppResult<Option<KeyFile>> {
        let path = match &self.place {
            KeyPlace::File(path) => path,
            KeyPlace::Memory(file) => return Ok(file.lock().clone()),
        };
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|err| corrupt(&err.to_string())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    /// The key file, which was there when the vault was opened.
    fn require_key_file(&self) -> AppResult<KeyFile> {
        self.read_key_file()?
            .ok_or_else(|| corrupt("the key file has disappeared"))
    }

    fn write_plain(&self, key: &[u8; KEY_LEN]) -> AppResult<()> {
        self.write_key_file(&KeyFile {
            version: 1,
            mode: "plain".into(),
            key: Some(BASE64.encode(key)),
            salt: None,
            wrapped: None,
        })
    }

    fn write_key_file(&self, file: &KeyFile) -> AppResult<()> {
        let path = match &self.place {
            KeyPlace::File(path) => path,
            KeyPlace::Memory(held) => {
                *held.lock() = Some(file.clone());
                return Ok(());
            }
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        replace_durably(path, &serde_json::to_vec_pretty(file)?)?;
        Ok(())
    }
}

/// Put `bytes` in place of the file at `path` so that, whatever happens to
/// the machine meanwhile, the file then holds either what it held before or
/// all of `bytes`.
///
/// A key file that is empty after a power cut is a vault nobody can open
/// again, and a file system may write a rename to the disk before the data
/// it names (APFS and NTFS give no order; ext4 only by a heuristic). So the
/// bytes go into a new file of their own, which is synced and only then
/// renamed into place.
fn replace_durably(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = temporary(path);
    // Left by an interrupted write, or by anybody who can write here.
    // Opening it again would keep its permissions and follow it if it is a
    // link, so it goes, and the file is made new.
    remove_if_there(&temporary)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    // Private from its first byte. Windows has no mode bits: the file
    // inherits the per-user ACL of the application data directory.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if let Err(err) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(err);
    }
    sync_directory(path);
    Ok(())
}

/// Where a key file is written before it is put in its place.
fn temporary(path: &Path) -> PathBuf {
    path.with_extension("key.tmp")
}

fn remove_if_there(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Remove what a write that was cut short has left beside the key file. Cut
/// short while the master password was being taken away, it holds the key in
/// the clear, beside a key file that says a password protects it.
fn remove_leftover(path: &Path) {
    let temporary = temporary(path);
    if let Err(err) = remove_if_there(&temporary) {
        tracing::warn!(
            %err, file = %temporary.display(),
            "a file left by an interrupted change of the master password could not be removed; it may hold the vault key, so remove it by hand"
        );
    }
}

/// Make the new name itself survive a power cut. The file is in place by
/// now, so a directory that cannot be synced (some file systems refuse) is
/// said in the log rather than reported as a key file that was not written.
#[cfg(unix)]
fn sync_directory(path: &Path) {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    if let Err(err) = std::fs::File::open(dir).and_then(|dir| dir.sync_all()) {
        tracing::warn!(%err, dir = %dir.display(), "the directory of the vault key file could not be synced");
    }
}

/// Windows cannot sync a directory without `unsafe`; NTFS journals the
/// rename, and the data it names was synced before it.
#[cfg(not(unix))]
fn sync_directory(_path: &Path) {}

fn derive(password: &str, salt: &[u8]) -> AppResult<Zeroizing<[u8; KEY_LEN]>> {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|err| AppError::internal(format!("key derivation failed: {err}")))?;
    Ok(key)
}

fn unwrap_key(file: &KeyFile, password: &str) -> AppResult<Zeroizing<[u8; KEY_LEN]>> {
    let salt = BASE64
        .decode(file.salt.as_deref().unwrap_or_default())
        .map_err(|_| corrupt("bad salt"))?;
    let wrapped = BASE64
        .decode(file.wrapped.as_deref().unwrap_or_default())
        .map_err(|_| corrupt("bad wrapped key"))?;
    if wrapped.len() <= NONCE_LEN {
        return Err(corrupt("the wrapped key is truncated"));
    }
    let (nonce, ciphertext) = wrapped.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| corrupt("bad nonce"))?;
    let kek = derive(password, &salt)?;
    let cipher = XChaCha20Poly1305::new_from_slice(kek.as_ref())
        .map_err(|_| AppError::internal("bad key length"))?;
    let key = cipher
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: ciphertext,
                aad: b"nocturne-vault-key",
            },
        )
        .map_err(|_| wrong_password())?;
    let key: [u8; KEY_LEN] = key
        .try_into()
        .map_err(|_| corrupt("the vault key has the wrong length"))?;
    Ok(Zeroizing::new(key))
}

/// What is stored under `id`, or `None` when this is not the key for it.
fn decrypt(
    key: &[u8; KEY_LEN],
    id: &str,
    nonce: &[u8],
    ciphertext: &[u8],
) -> Option<Zeroizing<Vec<u8>>> {
    let nonce: [u8; NONCE_LEN] = nonce.try_into().ok()?;
    XChaCha20Poly1305::new_from_slice(key)
        .ok()?
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: ciphertext,
                aad: id.as_bytes(),
            },
        )
        .ok()
        .map(Zeroizing::new)
}

/// The key out of a file that no master password protects.
fn plain_key(file: KeyFile) -> AppResult<Zeroizing<[u8; KEY_LEN]>> {
    if file.mode != "plain" {
        return Err(corrupt(&format!("unknown mode `{}`", file.mode)));
    }
    decode_key(&file.key.ok_or_else(|| corrupt("the key is missing"))?)
}

fn decode_key(encoded: &str) -> AppResult<Zeroizing<[u8; KEY_LEN]>> {
    let bytes = BASE64
        .decode(encoded)
        .map_err(|_| corrupt("the key is not valid base64"))?;
    let key: [u8; KEY_LEN] = bytes
        .try_into()
        .map_err(|_| corrupt("the key has the wrong length"))?;
    Ok(Zeroizing::new(key))
}

/// `details.reason` of a master password that is not it.
const WRONG_PASSWORD: &str = "wrong_password";

fn wrong_password() -> AppError {
    AppError::unauthorized("that is not the master password")
        .with_details(json!({ "reason": WRONG_PASSWORD }))
}

/// Whether a password was tried and was wrong: the one refusal that is a
/// guess, and is counted, slowed down and recorded.
pub(crate) fn is_wrong_password(err: &AppError) -> bool {
    err.details
        .as_ref()
        .is_some_and(|details| details["reason"] == WRONG_PASSWORD)
}

pub(crate) fn too_short() -> AppError {
    AppError::invalid(format!(
        "the master password needs at least {MIN_PASSWORD} characters"
    ))
    .with_details(json!({"field": "new"}))
}

/// Not the file's fault, and not a wrong password: the file is somebody
/// else's, or from before this vault was made anew.
fn foreign_key() -> AppError {
    AppError::conflict(
        "the file `vault.key` belongs to another vault: it opens none of the secrets stored here. Put the right `vault.key` back in its place; without one, move this file away and restart Nocturne, which then makes a new key, and enter the secrets again",
    )
    .with_details(json!({ "reason": "foreign_key" }))
}

fn corrupt(detail: &str) -> AppError {
    AppError::internal(format!(
        "the vault key file is damaged ({detail}); restore `vault.key` from a backup"
    ))
}

fn corrupt_secret(id: &str) -> AppError {
    AppError::internal(format!(
        "the stored secret `{id}` cannot be decrypted with this vault key (was the database copied without its `vault.key`?)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_vault() -> Vault {
        Vault::open(Arc::new(Store::in_memory().unwrap()), None).unwrap()
    }

    #[test]
    fn secrets_round_trip_and_are_not_stored_in_clear() {
        let store = Arc::new(Store::in_memory().unwrap());
        let vault = Vault::open(store.clone(), None).unwrap();
        vault.put("cred:1:password", "S3cret-Pa55").unwrap();
        assert_eq!(
            vault.get("cred:1:password").unwrap().unwrap().as_str(),
            "S3cret-Pa55"
        );
        assert!(vault.exists("cred:1:password").unwrap());
        assert!(vault.get("cred:1:missing").unwrap().is_none());

        let (_, ciphertext) = store.secret_get("cred:1:password").unwrap().unwrap();
        assert!(!ciphertext.windows(5).any(|window| window == b"S3cre"));
        // Same plaintext, fresh nonce: different ciphertext.
        vault.put("cred:2:password", "S3cret-Pa55").unwrap();
        assert_ne!(
            store.secret_get("cred:2:password").unwrap().unwrap().1,
            ciphertext
        );
    }

    #[test]
    fn ciphertext_is_bound_to_its_id() {
        let store = Arc::new(Store::in_memory().unwrap());
        let vault = Vault::open(store.clone(), None).unwrap();
        vault.put("cred:1:password", "alpha").unwrap();
        let (nonce, ciphertext) = store.secret_get("cred:1:password").unwrap().unwrap();
        store
            .secret_put("cred:2:password", &nonce, &ciphertext)
            .unwrap();
        assert!(
            vault.get("cred:2:password").is_err(),
            "a moved ciphertext must not decrypt"
        );
    }

    #[test]
    fn delete_by_prefix_removes_one_credential_only() {
        let vault = memory_vault();
        for id in [
            "cred:a:password",
            "cred:a:enable",
            "cred:ab:password",
            "cred:b:password",
        ] {
            vault.put(id, "x").unwrap();
        }
        vault.delete_prefix("cred:a:").unwrap();
        assert!(
            !vault.exists("cred:a:password").unwrap() && !vault.exists("cred:a:enable").unwrap()
        );
        assert!(
            vault.exists("cred:ab:password").unwrap() && vault.exists("cred:b:password").unwrap()
        );
    }

    #[test]
    fn key_file_persists_and_master_password_locks() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("n.db");
        let key_path = dir.path().join("vault.key");
        {
            let vault = Vault::open(Arc::new(Store::open(&db).unwrap()), Some(&key_path)).unwrap();
            assert_eq!(vault.state(), VaultState::Open);
            vault.put("s", "kept across restarts").unwrap();
            assert_eq!(
                vault.set_password(None, Some("short")).unwrap_err().code,
                "invalid"
            );
            vault
                .set_password(None, Some("correct horse battery"))
                .unwrap();
            assert_eq!(vault.state(), VaultState::Unlocked);
            assert!(
                !std::fs::read_to_string(&key_path)
                    .unwrap()
                    .contains("\"key\""),
                "the bare key must be gone from disk"
            );
        }
        let vault = Vault::open(Arc::new(Store::open(&db).unwrap()), Some(&key_path)).unwrap();
        assert_eq!(vault.state(), VaultState::Locked);
        assert_eq!(vault.get("s").unwrap_err().code, "unauthorized");
        assert_eq!(vault.put("t", "x").unwrap_err().code, "unauthorized");
        assert_eq!(
            vault.unlock("wrong password").unwrap_err().code,
            "unauthorized"
        );
        vault.unlock("correct horse battery").unwrap();
        assert_eq!(
            vault.get("s").unwrap().unwrap().as_str(),
            "kept across restarts"
        );

        // Changing and removing the password needs the current one.
        assert_eq!(
            vault
                .set_password(Some("nope nope nope"), None)
                .unwrap_err()
                .code,
            "unauthorized"
        );
        vault
            .set_password(Some("correct horse battery"), None)
            .unwrap();
        assert_eq!(vault.state(), VaultState::Open);
        vault.lock();
        assert_eq!(
            vault.state(),
            VaultState::Open,
            "an unprotected vault cannot be locked"
        );
        let reopened = Vault::open(Arc::new(Store::open(&db).unwrap()), Some(&key_path)).unwrap();
        assert_eq!(
            reopened.get("s").unwrap().unwrap().as_str(),
            "kept across restarts"
        );
    }

    #[test]
    fn a_change_of_the_password_that_was_cut_short_leaves_no_key_lying_about() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("n.db");
        let key_path = dir.path().join("vault.key");
        let open = || Vault::open(Arc::new(Store::open(&db).unwrap()), Some(&key_path)).unwrap();
        open().put("s", "value").unwrap();
        // What is on the disk when the power goes after the key was written
        // without its password, and before that file got its name.
        let in_the_clear = std::fs::read(&key_path).unwrap();
        open().set_password(None, Some("correct horse")).unwrap();
        let leftover = dir.path().join("vault.key.tmp");
        std::fs::write(&leftover, in_the_clear).unwrap();

        let vault = open();
        assert_eq!(
            vault.state(),
            VaultState::Locked,
            "the change did not happen"
        );
        assert!(
            !leftover.exists(),
            "the key lay in the clear beside a vault that says it is locked"
        );
        vault.unlock("correct horse").unwrap();
        assert_eq!(vault.get("s").unwrap().unwrap().as_str(), "value");
    }

    #[cfg(unix)]
    #[test]
    fn the_key_is_written_into_a_new_private_file_never_into_one_left_lying_there() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("vault.key");
        // What an interrupted write, or somebody who can write into the
        // data directory, may have left where the key is first written.
        let elsewhere = dir.path().join("elsewhere");
        std::fs::write(&elsewhere, "nothing of the vault").unwrap();
        std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.path().join("vault.key.tmp")).unwrap();

        let vault = Vault::open(
            Arc::new(Store::open(&dir.path().join("n.db")).unwrap()),
            Some(&key_path),
        )
        .unwrap();
        vault.put("s", "value").unwrap();

        assert_eq!(
            std::fs::read_to_string(&elsewhere).unwrap(),
            "nothing of the vault",
            "the key went through the link it found"
        );
        let metadata = std::fs::symlink_metadata(&key_path).unwrap();
        assert!(metadata.is_file(), "the key file is a file of its own");
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert!(!dir.path().join("vault.key.tmp").exists());
        let reopened = Vault::open(
            Arc::new(Store::open(&dir.path().join("n.db")).unwrap()),
            Some(&key_path),
        )
        .unwrap();
        assert_eq!(reopened.get("s").unwrap().unwrap().as_str(), "value");
    }

    #[test]
    fn a_database_without_its_key_file_explains_itself() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("n.db");
        let key_path = dir.path().join("vault.key");
        Vault::open(Arc::new(Store::open(&db).unwrap()), Some(&key_path))
            .unwrap()
            .put("s", "value")
            .unwrap();
        std::fs::remove_file(&key_path).unwrap();
        let vault = Vault::open(Arc::new(Store::open(&db).unwrap()), Some(&key_path)).unwrap();
        let message = vault.get("s").unwrap_err().message;
        assert!(message.contains("vault.key"), "{message}");
    }

    /// Who has neither the password nor an old copy moves `vault.key` away.
    /// The new key opens nothing of what is stored, and is still the key.
    #[test]
    fn a_vault_that_was_made_anew_still_opens_at_the_start_after() {
        let (dir, open) = vault_on_disk();
        open().put("s", "value").unwrap();
        std::fs::remove_file(dir.path().join("vault.key")).unwrap();
        for _ in 0..3 {
            let vault = open();
            assert_eq!(vault.state(), VaultState::Open);
            assert!(vault.get("s").is_err(), "it has to be entered again");
        }
        open().put("s", "entered again").unwrap();
        assert_eq!(open().get("s").unwrap().unwrap().as_str(), "entered again");
    }

    fn vault_on_disk() -> (tempfile::TempDir, impl Fn() -> Vault) {
        let dir = tempfile::tempdir().unwrap();
        let (db, key_path) = (dir.path().join("n.db"), dir.path().join("vault.key"));
        let open =
            move || Vault::open(Arc::new(Store::open(&db).unwrap()), Some(&key_path)).unwrap();
        (dir, open)
    }

    /// The key file of another installation, as it is or behind `password`.
    fn of_another_vault(password: Option<&str>) -> Vec<u8> {
        let (dir, open) = vault_on_disk();
        if password.is_some() {
            open().set_password(None, password).unwrap();
        } else {
            open();
        }
        std::fs::read(dir.path().join("vault.key")).unwrap()
    }

    fn assert_foreign(refused: AppResult<VaultState>) {
        let refused = refused.unwrap_err();
        assert!(refused.message.contains("another vault"), "{refused:?}");
        assert!(!is_wrong_password(&refused), "nobody guessed: {refused:?}");
    }

    #[test]
    fn a_locked_vault_is_not_opened_with_the_key_file_of_another() {
        let (dir, open) = vault_on_disk();
        let key_path = dir.path().join("vault.key");
        open().put("s", "value").unwrap();
        let right = std::fs::read(&key_path).unwrap();
        open().set_password(None, Some("correct horse")).unwrap();
        let vault = open();

        std::fs::write(&key_path, of_another_vault(None)).unwrap();
        assert_foreign(vault.unlock("whatever"));
        assert_eq!(vault.state(), VaultState::Locked);
        assert!(
            vault.put("t", "x").is_err(),
            "the right file could not open what is saved with the wrong one"
        );

        std::fs::write(&key_path, right).unwrap();
        vault.unlock("whatever").unwrap();
        assert_eq!(vault.get("s").unwrap().unwrap().as_str(), "value");
    }

    #[test]
    fn a_start_with_the_key_file_of_another_vault_leaves_it_locked_and_the_file_alone() {
        let (dir, open) = vault_on_disk();
        let key_path = dir.path().join("vault.key");
        open().put("s", "value").unwrap();
        let right = std::fs::read(&key_path).unwrap();
        let foreign = of_another_vault(None);
        std::fs::write(&key_path, &foreign).unwrap();

        let vault = open();
        assert_eq!(vault.state(), VaultState::Locked);
        assert_eq!(vault.status().problem, Some(VaultProblem::ForeignKey));
        assert!(vault.put("t", "x").is_err());
        assert_foreign(vault.unlock("whatever"));
        assert_eq!(std::fs::read(&key_path).unwrap(), foreign);

        std::fs::write(&key_path, right).unwrap();
        vault.unlock("whatever").unwrap();
        assert_eq!(vault.status().problem, None);
        assert_eq!(vault.get("s").unwrap().unwrap().as_str(), "value");
    }

    #[test]
    fn the_right_password_of_another_vaults_key_file_opens_and_changes_nothing() {
        let (dir, open) = vault_on_disk();
        let key_path = dir.path().join("vault.key");
        open().put("s", "value").unwrap();
        let foreign = of_another_vault(Some("battery staple"));
        std::fs::write(&key_path, &foreign).unwrap();

        let vault = open();
        assert_foreign(vault.unlock("battery staple"));
        assert_foreign(vault.set_password(Some("battery staple"), None));
        assert_eq!(vault.state(), VaultState::Locked);
        assert_eq!(std::fs::read(&key_path).unwrap(), foreign);
        assert!(is_wrong_password(&vault.unlock("not it").unwrap_err()));
    }

    #[test]
    fn a_vault_with_nothing_in_it_takes_any_key_and_a_damaged_secret_proves_nothing() {
        let (dir, open) = vault_on_disk();
        open();
        std::fs::write(dir.path().join("vault.key"), of_another_vault(None)).unwrap();
        let vault = open();
        assert_eq!(vault.state(), VaultState::Open);

        vault.put("a", "damaged").unwrap();
        vault.put("b", "value").unwrap();
        vault.store.secret_put("a", &[7; NONCE_LEN], b"?").unwrap();
        drop(vault);
        let vault = open();
        assert_eq!(vault.state(), VaultState::Open);
        assert_eq!(vault.get("b").unwrap().unwrap().as_str(), "value");
    }
}
