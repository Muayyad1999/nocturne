//! A map that is cheap to copy.
//!
//! The picture of the records is changed by copying it, changing the copy and
//! putting it in the place of the old one, so whoever is reading goes on
//! reading what they had, and a list that is only shown changes nothing. With
//! everything in one map that copy would be most of the cost of writing one
//! cable. Here the entries lie in 256 parts: a copy shares them all, and only
//! the parts that are touched afterwards are copied.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hash, RandomState};
use std::sync::Arc;

const PARTS: usize = 256;

pub struct Shards<K, V> {
    parts: Box<[Arc<HashMap<K, V>>]>,
    /// Which part a key lies in. The same for every copy.
    random: RandomState,
    len: usize,
}

impl<K, V> Clone for Shards<K, V> {
    fn clone(&self) -> Self {
        Shards {
            parts: self.parts.clone(),
            random: self.random.clone(),
            len: self.len,
        }
    }
}

impl<K, V> Default for Shards<K, V> {
    fn default() -> Self {
        // One empty map, shared by all parts until something is put in them.
        let empty = Arc::new(HashMap::new());
        Shards {
            parts: vec![empty; PARTS].into_boxed_slice(),
            random: RandomState::new(),
            len: 0,
        }
    }
}

impl<K: Eq + Hash + Clone, V: Clone> Shards<K, V> {
    fn part<Q: Hash + ?Sized>(&self, key: &Q) -> usize {
        // Taken from the upper bits: the maps inside use the lower ones, and
        // keys that share them would all lie in one corner of their part.
        (self.random.hash_one(key) >> 56) as usize % PARTS
    }

    pub fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.parts[self.part(key)].get(key)
    }

    pub fn contains<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.get(key).is_some()
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let part = self.part(&key);
        let old = Arc::make_mut(&mut self.parts[part]).insert(key, value);
        self.len += usize::from(old.is_none());
        old
    }

    pub fn remove<Q>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let part = self.part(key);
        // Looked up first: taking away what is not there copies nothing.
        if !self.parts[part].contains_key(key) {
            return None;
        }
        let old = Arc::make_mut(&mut self.parts[part]).remove(key);
        self.len -= usize::from(old.is_some());
        old
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// In no order.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.parts.iter().flat_map(|part| part.iter())
    }
}

/// Several things under one key, sorted, each once.
pub struct Lists<K, T>(Shards<K, Vec<T>>);

impl<K, T> Clone for Lists<K, T> {
    fn clone(&self) -> Self {
        Lists(self.0.clone())
    }
}

impl<K, T> Default for Lists<K, T> {
    fn default() -> Self {
        Lists(Shards::default())
    }
}

impl<K: Eq + Hash + Clone, T: Ord + Clone> Lists<K, T> {
    pub fn of<Q>(&self, key: &Q) -> &[T]
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.0.get(key).map(Vec::as_slice).unwrap_or_default()
    }

    /// In no order of the keys.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &[T])> {
        self.0.iter().map(|(key, list)| (key, list.as_slice()))
    }

    pub fn add(&mut self, key: K, item: T) {
        let part = self.0.part(&key);
        let list = Arc::make_mut(&mut self.0.parts[part]).entry(key);
        if matches!(list, std::collections::hash_map::Entry::Vacant(_)) {
            self.0.len += 1;
        }
        let list = list.or_default();
        if let Err(at) = list.binary_search(&item) {
            list.insert(at, item);
        }
    }

    pub fn take<Q>(&mut self, key: &Q, item: &T)
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        if self.of(key).binary_search(item).is_err() {
            return;
        }
        let part = self.0.part(key);
        let part = Arc::make_mut(&mut self.0.parts[part]);
        let empty = part.get_mut(key).is_some_and(|list| {
            if let Ok(at) = list.binary_search(item) {
                list.remove(at);
            }
            list.is_empty()
        });
        if empty {
            part.remove(key);
            self.0.len -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_does_not_see_what_is_done_to_the_other() {
        let mut one: Shards<String, u32> = Shards::default();
        for n in 0..5_000 {
            one.insert(n.to_string(), n);
        }
        let mut other = one.clone();
        other.insert("7".into(), 700);
        other.remove("8");
        assert_eq!(one.get("7"), Some(&7));
        assert_eq!(one.get("8"), Some(&8));
        assert_eq!((one.len(), other.len()), (5_000, 4_999));
        assert_eq!(other.get("7"), Some(&700));
        assert_eq!(other.iter().count(), 4_999);
        // And only what was touched is a second time in memory.
        let shared = one
            .parts
            .iter()
            .zip(&other.parts)
            .filter(|(one, other)| Arc::ptr_eq(one, other))
            .count();
        assert!(shared >= PARTS - 2, "{shared} parts are shared");
    }

    #[test]
    fn a_list_holds_each_thing_once_and_goes_with_its_last_one() {
        let mut lists: Lists<Option<String>, u32> = Lists::default();
        for item in [3, 1, 2, 3] {
            lists.add(None, item);
        }
        assert_eq!(lists.of(&None), [1, 2, 3]);
        lists.take(&None, &9);
        lists.take(&None, &2);
        assert_eq!(lists.of(&None), [1, 3]);
        lists.take(&None, &1);
        lists.take(&None, &3);
        assert!(lists.0.is_empty());
        assert_eq!(lists.of(&Some("nothing".into())), [0_u32; 0]);
    }
}
