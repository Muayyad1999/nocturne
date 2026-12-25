//! The packs in use: the bundled ones and those a person laid over them.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use super::{Own, Packs, Refused};

/// Holds the packs in use and changes them in one step. Whoever works with a
/// set keeps it until it is done, so a conclusion is never made half of the
/// old rules and half of the new.
#[derive(Debug)]
pub struct Shelf {
    bundled: Arc<Packs>,
    used: RwLock<Arc<Packs>>,
    own: Mutex<Vec<Own>>,
}

impl Default for Shelf {
    fn default() -> Self {
        Shelf::new(Packs::built_in())
    }
}

impl Shelf {
    pub fn new(bundled: Arc<Packs>) -> Shelf {
        Shelf {
            used: RwLock::new(Arc::clone(&bundled)),
            bundled,
            own: Mutex::new(Vec::new()),
        }
    }

    /// The packs in use now.
    pub fn used(&self) -> Arc<Packs> {
        Arc::clone(&self.used.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Takes a pack into use, in the place of the one with its name if there
    /// is one. When it is refused, or one laid over it does not fit any more,
    /// everything stays as it was.
    pub fn put(&self, pack: Own) -> Result<Arc<Packs>, Refused> {
        let mut own = self.own();
        let mut fresh = own.clone();
        match fresh.iter_mut().find(|known| known.name == pack.name) {
            Some(known) => *known = pack,
            None => fresh.push(pack),
        }
        self.take(&mut own, fresh)
    }

    /// Takes a pack out of use.
    pub fn remove(&self, name: &str) -> Result<Arc<Packs>, Refused> {
        let mut own = self.own();
        let fresh = own
            .iter()
            .filter(|known| known.name != name)
            .cloned()
            .collect();
        self.take(&mut own, fresh)
    }

    /// Lays all of these over the bundled packs, for the start of the
    /// application. One that does not fit any more, because the bundled ones
    /// have changed since, is left out and told, and the others are used.
    pub fn fill(&self, packs: Vec<Own>) -> Vec<Refused> {
        let mut own = self.own();
        let mut used = Arc::clone(&self.bundled);
        let mut refused = Vec::new();
        own.clear();
        for pack in packs {
            match used.lay_over(&pack) {
                Ok(with) => {
                    used = Arc::new(with);
                    own.push(pack);
                }
                Err(why) => refused.push(why),
            }
        }
        self.use_now(used);
        refused
    }

    fn take(&self, own: &mut Vec<Own>, fresh: Vec<Own>) -> Result<Arc<Packs>, Refused> {
        let mut used = Arc::clone(&self.bundled);
        for pack in &fresh {
            used = Arc::new(used.lay_over(pack)?);
        }
        *own = fresh;
        self.use_now(Arc::clone(&used));
        Ok(used)
    }

    fn use_now(&self, packs: Arc<Packs>) {
        *self.used.write().unwrap_or_else(PoisonError::into_inner) = packs;
    }

    fn own(&self) -> MutexGuard<'_, Vec<Own>> {
        self.own.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
