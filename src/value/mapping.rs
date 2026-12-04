//! Insertion-ordered YAML mappings.

use core::fmt;
use core::hash::{Hash, Hasher};
use core::mem;

use alloc::vec::Vec;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{Index, Value};

/// A YAML mapping in which keys and values are both [`Value`]s.
///
/// Entries retain insertion order. Lookup is linear in the number of entries,
/// which keeps the representation small and avoids a hashing dependency.
#[derive(Clone, Default)]
pub struct Mapping {
    pub(crate) entries: Vec<(Value, Value)>,
}

impl Mapping {
    /// Create an empty mapping.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an empty mapping with space for at least `capacity` entries.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
        }
    }

    /// Reserve space for at least `additional` more entries.
    pub fn reserve(&mut self, additional: usize) {
        self.entries.reserve(additional);
    }

    /// Shrink the backing allocation as much as possible.
    pub fn shrink_to_fit(&mut self) {
        self.entries.shrink_to_fit();
    }

    /// Insert a key-value pair, returning the previous value for an existing key.
    pub fn insert(&mut self, key: Value, value: Value) -> Option<Value> {
        if let Some(index) = self.position(&key) {
            return Some(mem::replace(&mut self.entries[index].1, value));
        }
        self.entries.push((key, value));
        None
    }

    /// Whether the mapping contains `index`.
    pub fn contains_key<I: Index>(&self, index: I) -> bool {
        self.get(index).is_some()
    }

    /// Return the value for `index`.
    pub fn get<I: Index>(&self, index: I) -> Option<&Value> {
        index.map_get(self)
    }

    /// Return the mutable value for `index`.
    pub fn get_mut<I: Index>(&mut self, index: I) -> Option<&mut Value> {
        index.map_get_mut(self)
    }

    /// Return the entry for in-place manipulation.
    pub fn entry(&mut self, key: Value) -> Entry<'_> {
        match self.position(&key) {
            Some(index) => Entry::Occupied(OccupiedEntry {
                mapping: self,
                index,
            }),
            None => Entry::Vacant(VacantEntry { mapping: self, key }),
        }
    }

    /// Remove a key, replacing its entry with the last entry.
    pub fn remove<I: Index>(&mut self, index: I) -> Option<Value> {
        self.swap_remove(index)
    }

    /// Remove and return a key-value pair, replacing its entry with the last entry.
    pub fn remove_entry<I: Index>(&mut self, index: I) -> Option<(Value, Value)> {
        index.map_swap_remove(self)
    }

    /// Remove a key, replacing its entry with the last entry.
    pub fn swap_remove<I: Index>(&mut self, index: I) -> Option<Value> {
        self.remove_entry(index).map(|(_, value)| value)
    }

    /// Remove and return a key-value pair, replacing its entry with the last entry.
    pub fn swap_remove_entry<I: Index>(&mut self, index: I) -> Option<(Value, Value)> {
        self.remove_entry(index)
    }

    /// Remove a key while preserving the order of the remaining entries.
    pub fn shift_remove<I: Index>(&mut self, index: I) -> Option<Value> {
        index.map_shift_remove(self).map(|(_, value)| value)
    }

    /// Remove and return a key-value pair while preserving entry order.
    pub fn shift_remove_entry<I: Index>(&mut self, index: I) -> Option<(Value, Value)> {
        index.map_shift_remove(self)
    }

    /// Retain only entries for which `keep` returns true.
    pub fn retain<F>(&mut self, mut keep: F)
    where
        F: FnMut(&Value, &mut Value) -> bool,
    {
        self.entries.retain_mut(|(key, value)| keep(key, value));
    }

    /// Return the capacity of the backing allocation.
    pub fn capacity(&self) -> usize {
        self.entries.capacity()
    }

    /// Return the number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the mapping is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Remove all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Iterate over entries in insertion order.
    pub fn iter(&self) -> Iter<'_> {
        Iter(self.entries.iter())
    }

    /// Iterate mutably over entries in insertion order.
    pub fn iter_mut(&mut self) -> IterMut<'_> {
        IterMut(self.entries.iter_mut())
    }

    /// Iterate over keys in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &Value> {
        self.entries.iter().map(|(key, _)| key)
    }

    /// Consume the mapping and iterate over keys in insertion order.
    pub fn into_keys(self) -> impl Iterator<Item = Value> {
        self.entries.into_iter().map(|(key, _)| key)
    }

    /// Iterate over values in insertion order.
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.entries.iter().map(|(_, value)| value)
    }

    /// Iterate mutably over values in insertion order.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Value> {
        self.entries.iter_mut().map(|(_, value)| value)
    }

    /// Consume the mapping and iterate over values in insertion order.
    pub fn into_values(self) -> impl Iterator<Item = Value> {
        self.entries.into_iter().map(|(_, value)| value)
    }

    pub(crate) fn position(&self, key: &Value) -> Option<usize> {
        self.entries
            .iter()
            .position(|(candidate, _)| candidate == key)
    }

    pub(crate) fn total_cmp(&self, other: &Self) -> core::cmp::Ordering {
        let mut left: Vec<_> = self.iter().collect();
        let mut right: Vec<_> = other.iter().collect();
        left.sort_by(|(ak, av), (bk, bv)| ak.total_cmp(bk).then_with(|| av.total_cmp(bv)));
        right.sort_by(|(ak, av), (bk, bv)| ak.total_cmp(bk).then_with(|| av.total_cmp(bv)));
        left.into_iter()
            .zip(right)
            .find_map(|((ak, av), (bk, bv))| {
                let ordering = ak.total_cmp(bk).then_with(|| av.total_cmp(bv));
                (ordering != core::cmp::Ordering::Equal).then_some(ordering)
            })
            .unwrap_or_else(|| self.len().cmp(&other.len()))
    }
}

impl PartialEq for Mapping {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .all(|(key, value)| other.get(key) == Some(value))
    }
}

impl Eq for Mapping {}

impl PartialOrd for Mapping {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.total_cmp(other))
    }
}

impl Hash for Mapping {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Equality ignores insertion order, so hashing must too. A small local
        // hasher keeps this usable without `std` or an external hash crate.
        let mut xor = 0u64;
        for (key, value) in self {
            let mut hasher = Fnv::default();
            key.hash(&mut hasher);
            value.hash(&mut hasher);
            xor ^= hasher.0;
        }
        xor.hash(state);
    }
}

#[derive(Default)]
struct Fnv(u64);

impl Hasher for Fnv {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut hash = if self.0 == 0 {
            0xcbf29ce484222325
        } else {
            self.0
        };
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        self.0 = hash;
    }
}

impl fmt::Debug for Mapping {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Mapping ")?;
        formatter.debug_map().entries(self).finish()
    }
}

impl Serialize for Mapping {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.len()))?;
        for (key, value) in self {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Mapping {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct MappingVisitor;

        impl<'de> serde::de::Visitor<'de> for MappingVisitor {
            type Value = Mapping;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a YAML mapping")
            }

            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut mapping = Mapping::with_capacity(access.size_hint().unwrap_or(0));
                while let Some((key, value)) = access.next_entry()? {
                    mapping.insert(key, value);
                }
                Ok(mapping)
            }
        }

        deserializer.deserialize_map(MappingVisitor)
    }
}

/// A view into an occupied or vacant mapping entry.
pub enum Entry<'a> {
    /// An existing key.
    Occupied(OccupiedEntry<'a>),
    /// A key which is not yet present.
    Vacant(VacantEntry<'a>),
}

impl<'a> Entry<'a> {
    /// Return the value, inserting `default` when vacant.
    pub fn or_insert(self, default: Value) -> &'a mut Value {
        match self {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(default),
        }
    }

    /// Return the value, computing and inserting `default` when vacant.
    pub fn or_insert_with<F>(self, default: F) -> &'a mut Value
    where
        F: FnOnce() -> Value,
    {
        self.or_insert_with_key(|_| default())
    }

    /// Return the value, computing and inserting `default` when vacant.
    pub fn or_insert_with_key<F>(self, default: F) -> &'a mut Value
    where
        F: FnOnce(&Value) -> Value,
    {
        match self {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let value = default(&entry.key);
                entry.insert(value)
            }
        }
    }

    /// Modify the existing value, if any, and return the entry.
    pub fn and_modify<F>(mut self, modify: F) -> Self
    where
        F: FnOnce(&mut Value),
    {
        if let Entry::Occupied(entry) = &mut self {
            modify(entry.get_mut());
        }
        self
    }

    /// Return a reference to the key.
    pub fn key(&self) -> &Value {
        match self {
            Entry::Occupied(entry) => entry.key(),
            Entry::Vacant(entry) => &entry.key,
        }
    }
}

/// An occupied mapping entry.
pub struct OccupiedEntry<'a> {
    mapping: &'a mut Mapping,
    index: usize,
}

impl<'a> OccupiedEntry<'a> {
    /// Return the key.
    pub fn key(&self) -> &Value {
        &self.mapping.entries[self.index].0
    }

    /// Return the value.
    pub fn get(&self) -> &Value {
        &self.mapping.entries[self.index].1
    }

    /// Return the mutable value.
    pub fn get_mut(&mut self) -> &mut Value {
        &mut self.mapping.entries[self.index].1
    }

    /// Consume the entry and return the mutable value.
    pub fn into_mut(self) -> &'a mut Value {
        &mut self.mapping.entries[self.index].1
    }

    /// Remove the entry and return its value.
    pub fn remove(self) -> Value {
        self.mapping.entries.swap_remove(self.index).1
    }
}

/// A vacant mapping entry.
pub struct VacantEntry<'a> {
    mapping: &'a mut Mapping,
    key: Value,
}

impl<'a> VacantEntry<'a> {
    /// Return the key which would be inserted.
    pub fn key(&self) -> &Value {
        &self.key
    }

    /// Insert `value` and return it mutably.
    pub fn insert(self, value: Value) -> &'a mut Value {
        let index = self.mapping.entries.len();
        self.mapping.entries.push((self.key, value));
        &mut self.mapping.entries[index].1
    }
}

/// A mapping iterator in insertion order.
pub struct Iter<'a>(core::slice::Iter<'a, (Value, Value)>);

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a Value, &'a Value);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(key, value)| (key, value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl DoubleEndedIterator for Iter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(key, value)| (key, value))
    }
}

impl ExactSizeIterator for Iter<'_> {}

/// A mutable mapping iterator in insertion order.
pub struct IterMut<'a>(core::slice::IterMut<'a, (Value, Value)>);

impl<'a> Iterator for IterMut<'a> {
    type Item = (&'a Value, &'a mut Value);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(key, value)| (&*key, value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl DoubleEndedIterator for IterMut<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(key, value)| (&*key, value))
    }
}

impl ExactSizeIterator for IterMut<'_> {}

impl IntoIterator for Mapping {
    type Item = (Value, Value);
    type IntoIter = alloc::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<'a> IntoIterator for &'a Mapping {
    type Item = (&'a Value, &'a Value);
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Mapping {
    type Item = (&'a Value, &'a mut Value);
    type IntoIter = IterMut<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<K, V> FromIterator<(K, V)> for Mapping
where
    K: Into<Value>,
    V: Into<Value>,
{
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self {
        let mut mapping = Mapping::new();
        mapping.extend(iter);
        mapping
    }
}

impl<K, V> Extend<(K, V)> for Mapping
where
    K: Into<Value>,
    V: Into<Value>,
{
    fn extend<T: IntoIterator<Item = (K, V)>>(&mut self, iter: T) {
        for (key, value) in iter {
            self.insert(key.into(), value.into());
        }
    }
}
