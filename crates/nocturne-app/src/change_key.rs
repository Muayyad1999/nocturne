//! The key to everything that changes a device over its web page or its
//! standard: who holds it may send a setting, and there is one.
//!
//! Reading and using go through the same door as changing, so "never from a
//! collector, never from an assistant's tool" cannot be left to whoever writes
//! the next one. [`Purpose::Change`] takes a reference to a [`ChangeKey`], a
//! key is made by [`AppBuilder::change_key`] and nowhere else, and that stops
//! the start of the program when it is asked a second time. The change engine
//! asks for it when it is set up, and hands it to nobody.

use nocturne_drivers::camera;

use crate::app::AppBuilder;

/// Held by the change engine. It cannot be copied, made or read from a file.
#[derive(Debug)]
pub struct ChangeKey(());

/// What a question to a camera or a recorder is for, and so what may go out.
#[derive(Clone, Copy, Debug)]
pub enum Purpose<'k> {
    Read,
    /// What a person does with the device right now: move it, switch its lamp.
    Use,
    Change(&'k ChangeKey),
}

impl Purpose<'_> {
    /// The same for the engines, which know no key.
    pub fn plain(self) -> camera::Purpose {
        match self {
            Purpose::Read => camera::Purpose::Read,
            Purpose::Use => camera::Purpose::Use,
            Purpose::Change(_) => camera::Purpose::Change,
        }
    }
}

impl AppBuilder {
    /// The one [`ChangeKey`]. For the change engine, in its `init`.
    ///
    /// # Panics
    /// When it was given out before. Two holders would mean that something
    /// beside the change engine can change a device, and a program that is
    /// built like that must not start.
    pub fn change_key(&mut self) -> ChangeKey {
        assert!(
            !std::mem::replace(&mut self.change_key_given, true),
            "the change key was asked for twice: only the change engine may hold it"
        );
        ChangeKey(())
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{AppBuilder, AppConfig};

    use super::*;

    #[test]
    fn the_change_key_is_given_once() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        let key = builder.change_key();
        assert_eq!(Purpose::Change(&key).plain(), camera::Purpose::Change);
        let second = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            builder.change_key();
        }));
        let why = second.expect_err("a second caller stops the start");
        let why = why.downcast_ref::<&str>().copied().unwrap_or_default();
        assert!(why.contains("only the change engine"), "{why}");
    }

    /// The core itself does not take it: it would be gone when the change
    /// engine is set up.
    #[test]
    fn nothing_in_the_core_takes_the_change_key() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        crate::init(&mut builder);
        builder.change_key();
    }
}
