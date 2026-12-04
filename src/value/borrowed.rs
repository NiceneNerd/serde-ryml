//! Dynamically typed YAML values which borrow scalar text.

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::mem;

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use serde::de::IntoDeserializer;
use serde::{Deserialize, Serialize};

use super::{Mapping, Number, Tag, TaggedValue, Value};
use crate::Error;

/// A borrowed YAML tag.
#[derive(Clone)]
pub struct BorrowedTag<'de> {
    pub(crate) string: Cow<'de, str>,
}

/// A borrowed tag and the value it applies to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Hash)]
pub struct BorrowedTaggedValue<'de> {
    /// The tag attached to `value`.
    pub tag: BorrowedTag<'de>,
    /// The tagged scalar, sequence or mapping.
    pub value: BorrowedValue<'de>,
}

/// A YAML value whose string and tag text can borrow from a parse tree.
///
/// Containers are owned. Use `from_tree` or `from_fixed_tree` to borrow scalar
/// text from an existing tree; `from_str` cannot return this type because its
/// internal tree is dropped before returning.
#[derive(Clone, Default, PartialEq)]
pub enum BorrowedValue<'de> {
    /// A YAML null.
    #[default]
    Null,
    /// A YAML boolean.
    Bool(bool),
    /// A YAML integer or floating-point number.
    Number(Number),
    /// A YAML string, borrowed when the deserializer provides one.
    String(Cow<'de, str>),
    /// A YAML sequence.
    Sequence(Vec<BorrowedValue<'de>>),
    /// A YAML mapping.
    Mapping(BorrowedMapping<'de>),
    /// A local YAML `!Tag` and its value.
    Tagged(Box<BorrowedTaggedValue<'de>>),
}

/// An insertion-ordered mapping of borrowed YAML values.
#[derive(Clone, Default)]
pub struct BorrowedMapping<'de> {
    pub(crate) entries: Vec<(BorrowedValue<'de>, BorrowedValue<'de>)>,
}

impl<'de> BorrowedTaggedValue<'de> {
    /// Convert this tagged value into an owned [`TaggedValue`], copying borrowed text.
    pub fn into_owned(self) -> TaggedValue {
        TaggedValue {
            tag: self.tag.into(),
            value: self.value.into(),
        }
    }
}

impl<'de> BorrowedTag<'de> {
    /// Construct a borrowed tag, with or without a leading `!`.
    ///
    /// # Panics
    ///
    /// Panics when `string` is empty.
    pub fn new(string: impl Into<Cow<'de, str>>) -> Self {
        let string = string.into();
        assert!(!string.is_empty(), "empty YAML tag is not allowed");
        Self { string }
    }

    /// Return the stored tag text, including any leading `!` supplied at construction.
    pub fn as_str(&self) -> &str {
        &self.string
    }

    /// Consume the tag and return its text.
    pub fn into_string(self) -> Cow<'de, str> {
        self.string
    }

    /// Convert this tag into an owned [`Tag`], copying any borrowed text.
    pub fn into_owned(self) -> Tag {
        self.into()
    }
}

fn nobang(maybe_banged: &str) -> &str {
    match maybe_banged.strip_prefix('!') {
        Some("") | None => maybe_banged,
        Some(unbanged) => unbanged,
    }
}

impl PartialEq for BorrowedTag<'_> {
    fn eq(&self, other: &Self) -> bool {
        nobang(&self.string) == nobang(&other.string)
    }
}

impl Eq for BorrowedTag<'_> {}

impl<T> PartialEq<T> for BorrowedTag<'_>
where
    T: ?Sized + AsRef<str>,
{
    fn eq(&self, other: &T) -> bool {
        nobang(&self.string) == nobang(other.as_ref())
    }
}

impl Ord for BorrowedTag<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        nobang(&self.string).cmp(nobang(&other.string))
    }
}

impl PartialOrd for BorrowedTag<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Hash for BorrowedTag<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        nobang(&self.string).hash(state);
    }
}

impl fmt::Display for BorrowedTag<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.string.starts_with('!') {
            formatter.write_str(&self.string)
        } else {
            write!(formatter, "!{}", self.string)
        }
    }
}

impl fmt::Debug for BorrowedTag<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl<'de> BorrowedValue<'de> {
    /// Convert this value into an owned [`Value`], copying any borrowed text.
    pub fn into_owned(self) -> Value {
        self.into()
    }

    /// Index into a sequence or mapping, returning `None` when absent or mistyped.
    pub fn get<I: super::BorrowedIndex<'de>>(&self, index: I) -> Option<&BorrowedValue<'de>> {
        index.index_into(self)
    }

    /// Index mutably into a sequence or mapping, returning `None` when absent or mistyped.
    pub fn get_mut<I: super::BorrowedIndex<'de>>(
        &mut self,
        index: I,
    ) -> Option<&mut BorrowedValue<'de>> {
        index.index_into_mut(self)
    }

    /// Whether this value, ignoring any tags, is null.
    pub fn is_null(&self) -> bool {
        matches!(self.untag_ref(), Self::Null)
    }

    /// Return `Some(())` when this value, ignoring any tags, is null.
    pub fn as_null(&self) -> Option<()> {
        self.is_null().then_some(())
    }

    /// Whether this value, ignoring any tags, is a boolean.
    pub fn is_bool(&self) -> bool {
        self.as_bool().is_some()
    }

    /// Return the boolean, ignoring any tags.
    pub fn as_bool(&self) -> Option<bool> {
        match self.untag_ref() {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is numeric.
    pub fn is_number(&self) -> bool {
        matches!(self.untag_ref(), Self::Number(_))
    }

    /// Whether this value is an integer representable as `i64`.
    pub fn is_i64(&self) -> bool {
        self.as_i64().is_some()
    }

    /// Return the number as `i64`, if it fits.
    pub fn as_i64(&self) -> Option<i64> {
        match self.untag_ref() {
            Self::Number(number) => number.as_i64(),
            _ => None,
        }
    }

    /// Whether this value is an integer representable as `u64`.
    pub fn is_u64(&self) -> bool {
        self.as_u64().is_some()
    }

    /// Return the number as `u64`, if it is nonnegative and fits.
    pub fn as_u64(&self) -> Option<u64> {
        match self.untag_ref() {
            Self::Number(number) => number.as_u64(),
            _ => None,
        }
    }

    /// Whether this value was represented as a floating-point number.
    pub fn is_f64(&self) -> bool {
        match self.untag_ref() {
            Self::Number(number) => number.is_f64(),
            _ => false,
        }
    }

    /// Return the number as `f64`.
    pub fn as_f64(&self) -> Option<f64> {
        match self.untag_ref() {
            Self::Number(number) => number.as_f64(),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is a string.
    pub fn is_string(&self) -> bool {
        self.as_str().is_some()
    }

    /// Return the string, ignoring any tags.
    pub fn as_str(&self) -> Option<&str> {
        match self.untag_ref() {
            Self::String(value) => Some(value.as_ref()),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is a sequence.
    pub fn is_sequence(&self) -> bool {
        self.as_sequence().is_some()
    }

    /// Return the sequence, ignoring any tags.
    pub fn as_sequence(&self) -> Option<&Vec<BorrowedValue<'de>>> {
        match self.untag_ref() {
            Self::Sequence(value) => Some(value),
            _ => None,
        }
    }

    /// Return the mutable sequence, ignoring any tags.
    pub fn as_sequence_mut(&mut self) -> Option<&mut Vec<BorrowedValue<'de>>> {
        match self.untag_mut() {
            Self::Sequence(value) => Some(value),
            _ => None,
        }
    }

    /// Whether this value, ignoring any tags, is a mapping.
    pub fn is_mapping(&self) -> bool {
        self.as_mapping().is_some()
    }

    /// Return the mapping, ignoring any tags.
    pub fn as_mapping(&self) -> Option<&BorrowedMapping<'de>> {
        match self.untag_ref() {
            Self::Mapping(value) => Some(value),
            _ => None,
        }
    }

    /// Return the mutable mapping, ignoring any tags.
    pub fn as_mapping_mut(&mut self) -> Option<&mut BorrowedMapping<'de>> {
        match self.untag_mut() {
            Self::Mapping(value) => Some(value),
            _ => None,
        }
    }

    /// Apply YAML `<<` merge keys throughout this value.
    pub fn apply_merge(&mut self) -> Result<(), Error> {
        use serde::de::Error as _;
        let mut stack = vec![self];
        while let Some(value) = stack.pop() {
            match value {
                BorrowedValue::Mapping(mapping) => {
                    match mapping.shift_remove("<<") {
                        Some(BorrowedValue::Mapping(merge)) => {
                            for (key, value) in merge {
                                mapping.entry(key).or_insert(value);
                            }
                        }
                        Some(BorrowedValue::Sequence(sequence)) => {
                            for value in sequence {
                                match value {
                                    BorrowedValue::Mapping(merge) => {
                                        for (key, value) in merge {
                                            mapping.entry(key).or_insert(value);
                                        }
                                    }
                                    _ => return Err(Error::custom("invalid YAML merge sequence")),
                                }
                            }
                        }
                        None => {}
                        Some(_) => return Err(Error::custom("invalid YAML merge value")),
                    }
                    stack.extend(mapping.values_mut());
                }
                BorrowedValue::Sequence(sequence) => stack.extend(sequence),
                BorrowedValue::Tagged(tagged) => stack.push(&mut tagged.value),
                _ => {}
            }
        }
        Ok(())
    }

    pub(crate) fn untag(self) -> Self {
        let mut current = self;
        while let BorrowedValue::Tagged(tagged) = current {
            current = tagged.value;
        }
        current
    }

    pub(crate) fn untag_ref(&self) -> &Self {
        let mut current = self;
        while let BorrowedValue::Tagged(tagged) = current {
            current = &tagged.value;
        }
        current
    }

    pub(crate) fn untag_mut(&mut self) -> &mut Self {
        let mut current = self;
        while let BorrowedValue::Tagged(tagged) = current {
            current = &mut tagged.value;
        }
        current
    }

    pub(crate) fn total_cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Null, Self::Null) => Ordering::Equal,
            (Self::Null, _) => Ordering::Less,
            (_, Self::Null) => Ordering::Greater,
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Bool(_), _) => Ordering::Less,
            (_, Self::Bool(_)) => Ordering::Greater,
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Number(_), _) => Ordering::Less,
            (_, Self::Number(_)) => Ordering::Greater,
            (Self::String(a), Self::String(b)) => a.cmp(b),
            (Self::String(_), _) => Ordering::Less,
            (_, Self::String(_)) => Ordering::Greater,
            (Self::Sequence(a), Self::Sequence(b)) => cmp_sequences(a, b),
            (Self::Sequence(_), _) => Ordering::Less,
            (_, Self::Sequence(_)) => Ordering::Greater,
            (Self::Mapping(a), Self::Mapping(b)) => a.total_cmp(b),
            (Self::Mapping(_), _) => Ordering::Less,
            (_, Self::Mapping(_)) => Ordering::Greater,
            (Self::Tagged(a), Self::Tagged(b)) => {
                a.tag.cmp(&b.tag).then_with(|| a.value.total_cmp(&b.value))
            }
        }
    }
}

fn cmp_sequences<'de>(left: &[BorrowedValue<'de>], right: &[BorrowedValue<'de>]) -> Ordering {
    for (a, b) in left.iter().zip(right.iter()) {
        let ordering = a.total_cmp(b);
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    left.len().cmp(&right.len())
}

impl Eq for BorrowedValue<'_> {}

impl PartialOrd for BorrowedValue<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.total_cmp(other))
    }
}

impl Hash for BorrowedValue<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        mem::discriminant(self).hash(state);
        match self {
            Self::Null => {}
            Self::Bool(value) => value.hash(state),
            Self::Number(value) => value.hash(state),
            Self::String(value) => value.hash(state),
            Self::Sequence(value) => value.hash(state),
            Self::Mapping(value) => value.hash(state),
            Self::Tagged(value) => value.hash(state),
        }
    }
}

impl fmt::Debug for BorrowedValue<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => formatter.write_str("Null"),
            Self::Bool(value) => write!(formatter, "Bool({value})"),
            Self::Number(value) => fmt::Debug::fmt(value, formatter),
            Self::String(value) => write!(formatter, "String({value:?})"),
            Self::Sequence(value) => {
                formatter.write_str("Sequence ")?;
                formatter.debug_list().entries(value).finish()
            }
            Self::Mapping(value) => fmt::Debug::fmt(value, formatter),
            Self::Tagged(value) => fmt::Debug::fmt(value, formatter),
        }
    }
}

impl<'de> BorrowedMapping<'de> {
    /// Convert this mapping into an owned [`Mapping`], copying any borrowed text.
    pub fn into_owned(self) -> Mapping {
        self.into()
    }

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

    /// Insert a key-value pair, returning the previous value for an existing key.
    pub fn insert(
        &mut self,
        key: BorrowedValue<'de>,
        value: BorrowedValue<'de>,
    ) -> Option<BorrowedValue<'de>> {
        if let Some(index) = self.position(&key) {
            return Some(mem::replace(&mut self.entries[index].1, value));
        }
        self.entries.push((key, value));
        None
    }

    /// Whether the mapping contains `index`.
    pub fn contains_key<I: super::BorrowedIndex<'de>>(&self, index: I) -> bool {
        self.get(index).is_some()
    }

    /// Return the value for `index`.
    pub fn get<I: super::BorrowedIndex<'de>>(&self, index: I) -> Option<&BorrowedValue<'de>> {
        index.map_get(self)
    }

    /// Return the mutable value for `index`.
    pub fn get_mut<I: super::BorrowedIndex<'de>>(
        &mut self,
        index: I,
    ) -> Option<&mut BorrowedValue<'de>> {
        index.map_get_mut(self)
    }

    /// Return the entry for in-place manipulation.
    pub fn entry(&mut self, key: BorrowedValue<'de>) -> BorrowedEntry<'_, 'de> {
        match self.position(&key) {
            Some(index) => BorrowedEntry::Occupied(BorrowedOccupiedEntry {
                mapping: self,
                index,
            }),
            None => BorrowedEntry::Vacant(BorrowedVacantEntry { mapping: self, key }),
        }
    }

    /// Remove a key while preserving the order of the remaining entries.
    pub fn shift_remove<I: super::BorrowedIndex<'de>>(
        &mut self,
        index: I,
    ) -> Option<BorrowedValue<'de>> {
        index.map_shift_remove(self).map(|(_, value)| value)
    }

    /// Remove and return a pair while preserving entry order.
    pub fn shift_remove_entry<I: super::BorrowedIndex<'de>>(
        &mut self,
        index: I,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        index.map_shift_remove(self)
    }

    /// Remove a key, replacing its entry with the last entry.
    pub fn swap_remove<I: super::BorrowedIndex<'de>>(
        &mut self,
        index: I,
    ) -> Option<BorrowedValue<'de>> {
        index.map_swap_remove(self).map(|(_, value)| value)
    }

    /// Remove and return a pair, replacing its entry with the last entry.
    pub fn swap_remove_entry<I: super::BorrowedIndex<'de>>(
        &mut self,
        index: I,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        index.map_swap_remove(self)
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
    pub fn iter(&self) -> BorrowedIter<'_, 'de> {
        BorrowedIter(self.entries.iter())
    }

    /// Iterate mutably over entries in insertion order.
    pub fn iter_mut(&mut self) -> BorrowedIterMut<'_, 'de> {
        BorrowedIterMut(self.entries.iter_mut())
    }

    /// Iterate over keys in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &BorrowedValue<'de>> {
        self.entries.iter().map(|(key, _)| key)
    }

    /// Iterate over values in insertion order.
    pub fn values(&self) -> impl Iterator<Item = &BorrowedValue<'de>> {
        self.entries.iter().map(|(_, value)| value)
    }

    /// Iterate mutably over values in insertion order.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut BorrowedValue<'de>> {
        self.entries.iter_mut().map(|(_, value)| value)
    }

    /// Consume the mapping and iterate over keys in insertion order.
    pub fn into_keys(self) -> impl Iterator<Item = BorrowedValue<'de>> {
        self.entries.into_iter().map(|(key, _)| key)
    }

    /// Consume the mapping and iterate over values in insertion order.
    pub fn into_values(self) -> impl Iterator<Item = BorrowedValue<'de>> {
        self.entries.into_iter().map(|(_, value)| value)
    }

    /// Retain only entries for which `keep` returns true.
    pub fn retain<F>(&mut self, mut keep: F)
    where
        F: FnMut(&BorrowedValue<'de>, &mut BorrowedValue<'de>) -> bool,
    {
        self.entries.retain_mut(|(key, value)| keep(key, value));
    }

    pub(crate) fn position(&self, key: &BorrowedValue<'de>) -> Option<usize> {
        self.entries
            .iter()
            .position(|(candidate, _)| candidate == key)
    }

    pub(crate) fn total_cmp(&self, other: &Self) -> Ordering {
        let mut left: Vec<_> = self.iter().collect();
        let mut right: Vec<_> = other.iter().collect();
        left.sort_by(|(ak, av), (bk, bv)| ak.total_cmp(bk).then_with(|| av.total_cmp(bv)));
        right.sort_by(|(ak, av), (bk, bv)| ak.total_cmp(bk).then_with(|| av.total_cmp(bv)));
        left.into_iter()
            .zip(right)
            .find_map(|((ak, av), (bk, bv))| {
                let ordering = ak.total_cmp(bk).then_with(|| av.total_cmp(bv));
                (ordering != Ordering::Equal).then_some(ordering)
            })
            .unwrap_or_else(|| self.len().cmp(&other.len()))
    }
}

impl PartialEq for BorrowedMapping<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .all(|(key, value)| other.get(key) == Some(value))
    }
}

impl Eq for BorrowedMapping<'_> {}

impl PartialOrd for BorrowedMapping<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.total_cmp(other))
    }
}

impl Hash for BorrowedMapping<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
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

impl fmt::Debug for BorrowedMapping<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Mapping ")?;
        formatter.debug_map().entries(self).finish()
    }
}

impl Serialize for BorrowedMapping<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.len()))?;
        for (key, value) in self {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl Serialize for BorrowedTaggedValue<'_> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        struct SerializeTag<'a, 'de>(&'a BorrowedTag<'de>);

        impl Serialize for SerializeTag<'_, '_> {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: serde::Serializer,
            {
                serializer.collect_str(self.0)
            }
        }

        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(&SerializeTag(&self.tag), &self.value)?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for BorrowedMapping<'de> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct MappingVisitor;

        impl<'de> serde::de::Visitor<'de> for MappingVisitor {
            type Value = BorrowedMapping<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a YAML mapping")
            }

            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: serde::de::MapAccess<'de>,
            {
                let mut mapping = BorrowedMapping::with_capacity(access.size_hint().unwrap_or(0));
                while let Some((key, value)) = access.next_entry()? {
                    mapping.insert(key, value);
                }
                Ok(mapping)
            }
        }

        deserializer.deserialize_map(MappingVisitor)
    }
}

/// A view into an occupied or vacant borrowed mapping entry.
pub enum BorrowedEntry<'a, 'de> {
    /// An existing key.
    Occupied(BorrowedOccupiedEntry<'a, 'de>),
    /// A key which is not yet present.
    Vacant(BorrowedVacantEntry<'a, 'de>),
}

impl<'a, 'de> BorrowedEntry<'a, 'de> {
    /// Return the value, inserting `default` when vacant.
    pub fn or_insert(self, default: BorrowedValue<'de>) -> &'a mut BorrowedValue<'de> {
        match self {
            Self::Occupied(entry) => entry.into_mut(),
            Self::Vacant(entry) => entry.insert(default),
        }
    }

    /// Return the value, computing and inserting `default` when vacant.
    pub fn or_insert_with<F>(self, default: F) -> &'a mut BorrowedValue<'de>
    where
        F: FnOnce() -> BorrowedValue<'de>,
    {
        match self {
            Self::Occupied(entry) => entry.into_mut(),
            Self::Vacant(entry) => entry.insert(default()),
        }
    }

    /// Modify the existing value, if any, and return the entry.
    pub fn and_modify<F>(mut self, modify: F) -> Self
    where
        F: FnOnce(&mut BorrowedValue<'de>),
    {
        if let Self::Occupied(entry) = &mut self {
            modify(entry.get_mut());
        }
        self
    }

    /// Return a reference to the key.
    pub fn key(&self) -> &BorrowedValue<'de> {
        match self {
            Self::Occupied(entry) => entry.key(),
            Self::Vacant(entry) => &entry.key,
        }
    }
}

/// An occupied borrowed mapping entry.
pub struct BorrowedOccupiedEntry<'a, 'de> {
    mapping: &'a mut BorrowedMapping<'de>,
    index: usize,
}

impl<'a, 'de> BorrowedOccupiedEntry<'a, 'de> {
    /// Return the key.
    pub fn key(&self) -> &BorrowedValue<'de> {
        &self.mapping.entries[self.index].0
    }

    /// Return the value.
    pub fn get(&self) -> &BorrowedValue<'de> {
        &self.mapping.entries[self.index].1
    }

    /// Return the mutable value.
    pub fn get_mut(&mut self) -> &mut BorrowedValue<'de> {
        &mut self.mapping.entries[self.index].1
    }

    /// Consume the entry and return the mutable value.
    pub fn into_mut(self) -> &'a mut BorrowedValue<'de> {
        &mut self.mapping.entries[self.index].1
    }

    /// Remove the entry and return its value.
    pub fn remove(self) -> BorrowedValue<'de> {
        self.mapping.entries.swap_remove(self.index).1
    }
}

/// A vacant borrowed mapping entry.
pub struct BorrowedVacantEntry<'a, 'de> {
    mapping: &'a mut BorrowedMapping<'de>,
    key: BorrowedValue<'de>,
}

impl<'a, 'de> BorrowedVacantEntry<'a, 'de> {
    /// Return the key which would be inserted.
    pub fn key(&self) -> &BorrowedValue<'de> {
        &self.key
    }

    /// Insert `value` and return it mutably.
    pub fn insert(self, value: BorrowedValue<'de>) -> &'a mut BorrowedValue<'de> {
        let index = self.mapping.entries.len();
        self.mapping.entries.push((self.key, value));
        &mut self.mapping.entries[index].1
    }
}

/// A borrowed mapping iterator in insertion order.
pub struct BorrowedIter<'a, 'de>(core::slice::Iter<'a, (BorrowedValue<'de>, BorrowedValue<'de>)>);

impl<'a, 'de> Iterator for BorrowedIter<'a, 'de> {
    type Item = (&'a BorrowedValue<'de>, &'a BorrowedValue<'de>);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(key, value)| (key, value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl DoubleEndedIterator for BorrowedIter<'_, '_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(key, value)| (key, value))
    }
}

impl ExactSizeIterator for BorrowedIter<'_, '_> {}

/// A mutable borrowed mapping iterator in insertion order.
pub struct BorrowedIterMut<'a, 'de>(
    core::slice::IterMut<'a, (BorrowedValue<'de>, BorrowedValue<'de>)>,
);

impl<'a, 'de> Iterator for BorrowedIterMut<'a, 'de> {
    type Item = (&'a BorrowedValue<'de>, &'a mut BorrowedValue<'de>);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(key, value)| (&*key, value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl DoubleEndedIterator for BorrowedIterMut<'_, '_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(key, value)| (&*key, value))
    }
}

impl ExactSizeIterator for BorrowedIterMut<'_, '_> {}

impl<'de> IntoIterator for BorrowedMapping<'de> {
    type Item = (BorrowedValue<'de>, BorrowedValue<'de>);
    type IntoIter = alloc::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<'a, 'de> IntoIterator for &'a BorrowedMapping<'de> {
    type Item = (&'a BorrowedValue<'de>, &'a BorrowedValue<'de>);
    type IntoIter = BorrowedIter<'a, 'de>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, 'de> IntoIterator for &'a mut BorrowedMapping<'de> {
    type Item = (&'a BorrowedValue<'de>, &'a mut BorrowedValue<'de>);
    type IntoIter = BorrowedIterMut<'a, 'de>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<'de, K, V> FromIterator<(K, V)> for BorrowedMapping<'de>
where
    K: Into<BorrowedValue<'de>>,
    V: Into<BorrowedValue<'de>>,
{
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self {
        let mut mapping = BorrowedMapping::new();
        mapping.extend(iter);
        mapping
    }
}

impl<'de, K, V> Extend<(K, V)> for BorrowedMapping<'de>
where
    K: Into<BorrowedValue<'de>>,
    V: Into<BorrowedValue<'de>>,
{
    fn extend<T: IntoIterator<Item = (K, V)>>(&mut self, iter: T) {
        for (key, value) in iter {
            self.insert(key.into(), value.into());
        }
    }
}

impl From<bool> for BorrowedValue<'_> {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

macro_rules! from_number {
    ($($ty:ident)*) => {$(
        impl From<$ty> for BorrowedValue<'_> {
            fn from(value: $ty) -> Self {
                Self::Number(value.into())
            }
        }
    )*};
}

from_number!(i8 i16 i32 i64 isize u8 u16 u32 u64 usize f32 f64);

impl<'de> From<&'de str> for BorrowedValue<'de> {
    fn from(value: &'de str) -> Self {
        Self::String(Cow::Borrowed(value))
    }
}

impl From<String> for BorrowedValue<'_> {
    fn from(value: String) -> Self {
        Self::String(Cow::Owned(value))
    }
}

impl<'de> From<Cow<'de, str>> for BorrowedValue<'de> {
    fn from(value: Cow<'de, str>) -> Self {
        Self::String(value)
    }
}

impl<'de> From<BorrowedMapping<'de>> for BorrowedValue<'de> {
    fn from(value: BorrowedMapping<'de>) -> Self {
        Self::Mapping(value)
    }
}

impl<'de, T: Into<BorrowedValue<'de>>> From<Vec<T>> for BorrowedValue<'de> {
    fn from(value: Vec<T>) -> Self {
        Self::Sequence(value.into_iter().map(Into::into).collect())
    }
}

impl<'de, T: Into<BorrowedValue<'de>>> FromIterator<T> for BorrowedValue<'de> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::Sequence(iter.into_iter().map(Into::into).collect())
    }
}

impl PartialEq<str> for BorrowedValue<'_> {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == Some(other)
    }
}

impl PartialEq<&str> for BorrowedValue<'_> {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == Some(*other)
    }
}

impl PartialEq<String> for BorrowedValue<'_> {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == Some(other)
    }
}

impl PartialEq<bool> for BorrowedValue<'_> {
    fn eq(&self, other: &bool) -> bool {
        self.as_bool() == Some(*other)
    }
}

macro_rules! partial_eq_number {
    ($($ty:ty),* => $method:ident, $base:ty) => {$(
        impl PartialEq<$ty> for BorrowedValue<'_> {
            fn eq(&self, other: &$ty) -> bool {
                self.$method() == Some(*other as $base)
            }
        }
    )*};
}

partial_eq_number!(i8, i16, i32, i64, isize => as_i64, i64);
partial_eq_number!(u8, u16, u32, u64, usize => as_u64, u64);
partial_eq_number!(f32, f64 => as_f64, f64);

impl<'de> From<BorrowedTag<'de>> for Tag {
    fn from(value: BorrowedTag<'de>) -> Self {
        Self::new(value.string.into_owned())
    }
}

impl<'de> From<BorrowedValue<'de>> for Value {
    fn from(value: BorrowedValue<'de>) -> Self {
        match value {
            BorrowedValue::Null => Value::Null,
            BorrowedValue::Bool(value) => Value::Bool(value),
            BorrowedValue::Number(value) => Value::Number(value),
            BorrowedValue::String(value) => Value::String(value.into_owned()),
            BorrowedValue::Sequence(value) => {
                Value::Sequence(value.into_iter().map(Into::into).collect())
            }
            BorrowedValue::Mapping(value) => Value::Mapping(value.into()),
            BorrowedValue::Tagged(value) => Value::Tagged(Box::new(TaggedValue {
                tag: value.tag.into(),
                value: value.value.into(),
            })),
        }
    }
}

impl<'de> IntoDeserializer<'de, Error> for BorrowedValue<'de> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self::Deserializer {
        self
    }
}

impl<'de> From<BorrowedMapping<'de>> for Mapping {
    fn from(value: BorrowedMapping<'de>) -> Self {
        value
            .entries
            .into_iter()
            .map(|(key, value)| (Value::from(key), Value::from(value)))
            .collect()
    }
}

impl<'de> From<&'de Value> for BorrowedValue<'de> {
    fn from(value: &'de Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(value) => Self::Bool(*value),
            Value::Number(value) => Self::Number(*value),
            Value::String(value) => Self::String(Cow::Borrowed(value)),
            Value::Sequence(value) => Self::Sequence(value.iter().map(Into::into).collect()),
            Value::Mapping(value) => Self::Mapping(value.into()),
            Value::Tagged(value) => Self::Tagged(Box::new(BorrowedTaggedValue {
                tag: BorrowedTag::new(Cow::Borrowed(value.tag.as_str())),
                value: (&value.value).into(),
            })),
        }
    }
}

impl<'de> From<&'de Mapping> for BorrowedMapping<'de> {
    fn from(value: &'de Mapping) -> Self {
        value
            .iter()
            .map(|(key, value)| (BorrowedValue::from(key), BorrowedValue::from(value)))
            .collect()
    }
}

impl From<Value> for BorrowedValue<'static> {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(value) => Self::Bool(value),
            Value::Number(value) => Self::Number(value),
            Value::String(value) => Self::String(Cow::Owned(value)),
            Value::Sequence(value) => Self::Sequence(value.into_iter().map(Into::into).collect()),
            Value::Mapping(value) => Self::Mapping(value.into()),
            Value::Tagged(value) => Self::Tagged(Box::new(BorrowedTaggedValue {
                tag: BorrowedTag::new(Cow::Owned(value.tag.into_string())),
                value: value.value.into(),
            })),
        }
    }
}

impl From<Mapping> for BorrowedMapping<'static> {
    fn from(value: Mapping) -> Self {
        value
            .into_iter()
            .map(|(key, value)| (BorrowedValue::from(key), BorrowedValue::from(value)))
            .collect()
    }
}
