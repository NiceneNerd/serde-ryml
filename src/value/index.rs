//! Indexing for owned and borrowed YAML values.

use core::fmt::Debug;
use core::ops;

use alloc::borrow::ToOwned;
use alloc::string::String;

use super::{BorrowedValue, Mapping, Value};

mod private {
    use super::{BorrowedValue, String, Value};

    pub trait Sealed {}

    impl Sealed for Value {}
    impl Sealed for BorrowedValue<'_> {}
    impl Sealed for str {}
    impl Sealed for String {}
    impl Sealed for usize {}
    impl<T: ?Sized> Sealed for &T {}
}

/// A type which can index into a [`Value`] or [`Mapping`].
pub trait Index: private::Sealed {
    #[doc(hidden)]
    fn index_into<'v>(&self, value: &'v Value) -> Option<&'v Value>;
    #[doc(hidden)]
    fn index_into_mut<'v>(&self, value: &'v mut Value) -> Option<&'v mut Value>;
    #[doc(hidden)]
    fn index_or_insert<'v>(&self, value: &'v mut Value) -> &'v mut Value;
    #[doc(hidden)]
    fn map_get<'v>(&self, mapping: &'v Mapping) -> Option<&'v Value>;
    #[doc(hidden)]
    fn map_get_mut<'v>(&self, mapping: &'v mut Mapping) -> Option<&'v mut Value>;
    #[doc(hidden)]
    fn map_swap_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)>;
    #[doc(hidden)]
    fn map_shift_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)>;
}

fn index_or_insert_mapping<'v, I>(index: &I, value: &'v mut Value) -> &'v mut Value
where
    I: ?Sized + Index + ToOwned + Debug,
    Value: From<I::Owned>,
{
    if value.is_null() {
        *value = Value::Mapping(Mapping::new());
    }
    let mut current = value;
    loop {
        match current {
            Value::Mapping(mapping) => {
                return mapping
                    .entry(index.to_owned().into())
                    .or_insert(Value::Null);
            }
            Value::Tagged(tagged) => current = &mut tagged.value,
            _ => {
                assert!(
                    matches!(current, Value::Mapping(_)),
                    "cannot access key {index:?} in this YAML value"
                );
            }
        }
    }
}

impl Index for Value {
    fn index_into<'v>(&self, value: &'v Value) -> Option<&'v Value> {
        self.map_get(value.as_mapping()?)
    }

    fn index_into_mut<'v>(&self, value: &'v mut Value) -> Option<&'v mut Value> {
        self.map_get_mut(value.as_mapping_mut()?)
    }

    fn index_or_insert<'v>(&self, value: &'v mut Value) -> &'v mut Value {
        index_or_insert_mapping(self, value)
    }

    fn map_get<'v>(&self, mapping: &'v Mapping) -> Option<&'v Value> {
        let index = mapping.position(self)?;
        Some(&mapping.entries[index].1)
    }

    fn map_get_mut<'v>(&self, mapping: &'v mut Mapping) -> Option<&'v mut Value> {
        let index = mapping.position(self)?;
        Some(&mut mapping.entries[index].1)
    }

    fn map_swap_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        let index = mapping.position(self)?;
        Some(mapping.entries.swap_remove(index))
    }

    fn map_shift_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        let index = mapping.position(self)?;
        Some(mapping.entries.remove(index))
    }
}

impl Index for str {
    fn index_into<'v>(&self, value: &'v Value) -> Option<&'v Value> {
        self.map_get(value.as_mapping()?)
    }

    fn index_into_mut<'v>(&self, value: &'v mut Value) -> Option<&'v mut Value> {
        self.map_get_mut(value.as_mapping_mut()?)
    }

    fn index_or_insert<'v>(&self, value: &'v mut Value) -> &'v mut Value {
        index_or_insert_mapping(self, value)
    }

    fn map_get<'v>(&self, mapping: &'v Mapping) -> Option<&'v Value> {
        mapping
            .entries
            .iter()
            .find(|(key, _)| key.as_str() == Some(self))
            .map(|(_, value)| value)
    }

    fn map_get_mut<'v>(&self, mapping: &'v mut Mapping) -> Option<&'v mut Value> {
        mapping
            .entries
            .iter_mut()
            .find(|(key, _)| key.as_str() == Some(self))
            .map(|(_, value)| value)
    }

    fn map_swap_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        let index = mapping
            .entries
            .iter()
            .position(|(key, _)| key.as_str() == Some(self))?;
        Some(mapping.entries.swap_remove(index))
    }

    fn map_shift_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        let index = mapping
            .entries
            .iter()
            .position(|(key, _)| key.as_str() == Some(self))?;
        Some(mapping.entries.remove(index))
    }
}

impl Index for String {
    fn index_into<'v>(&self, value: &'v Value) -> Option<&'v Value> {
        self.as_str().index_into(value)
    }

    fn index_into_mut<'v>(&self, value: &'v mut Value) -> Option<&'v mut Value> {
        self.as_str().index_into_mut(value)
    }

    fn index_or_insert<'v>(&self, value: &'v mut Value) -> &'v mut Value {
        self.as_str().index_or_insert(value)
    }

    fn map_get<'v>(&self, mapping: &'v Mapping) -> Option<&'v Value> {
        self.as_str().map_get(mapping)
    }

    fn map_get_mut<'v>(&self, mapping: &'v mut Mapping) -> Option<&'v mut Value> {
        self.as_str().map_get_mut(mapping)
    }

    fn map_swap_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        self.as_str().map_swap_remove(mapping)
    }

    fn map_shift_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        self.as_str().map_shift_remove(mapping)
    }
}

impl<T> Index for &T
where
    T: ?Sized + Index,
{
    fn index_into<'v>(&self, value: &'v Value) -> Option<&'v Value> {
        (**self).index_into(value)
    }

    fn index_into_mut<'v>(&self, value: &'v mut Value) -> Option<&'v mut Value> {
        (**self).index_into_mut(value)
    }

    fn index_or_insert<'v>(&self, value: &'v mut Value) -> &'v mut Value {
        (**self).index_or_insert(value)
    }

    fn map_get<'v>(&self, mapping: &'v Mapping) -> Option<&'v Value> {
        (**self).map_get(mapping)
    }

    fn map_get_mut<'v>(&self, mapping: &'v mut Mapping) -> Option<&'v mut Value> {
        (**self).map_get_mut(mapping)
    }

    fn map_swap_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        (**self).map_swap_remove(mapping)
    }

    fn map_shift_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        (**self).map_shift_remove(mapping)
    }
}

impl Index for usize {
    fn index_into<'v>(&self, value: &'v Value) -> Option<&'v Value> {
        match value.untag_ref() {
            Value::Sequence(sequence) => sequence.get(*self),
            Value::Mapping(mapping) => self.map_get(mapping),
            _ => None,
        }
    }

    fn index_into_mut<'v>(&self, value: &'v mut Value) -> Option<&'v mut Value> {
        match value.untag_mut() {
            Value::Sequence(sequence) => sequence.get_mut(*self),
            Value::Mapping(mapping) => self.map_get_mut(mapping),
            _ => None,
        }
    }

    fn index_or_insert<'v>(&self, value: &'v mut Value) -> &'v mut Value {
        let mut current = value;
        loop {
            match current {
                Value::Sequence(sequence) => {
                    let len = sequence.len();
                    assert!(
                        *self < len,
                        "cannot access index {self} of YAML sequence of length {len}"
                    );
                    return &mut sequence[*self];
                }
                Value::Mapping(mapping) => {
                    return mapping.entry((*self).into()).or_insert(Value::Null);
                }
                Value::Tagged(tagged) => current = &mut tagged.value,
                _ => {
                    assert!(
                        matches!(current, Value::Mapping(_) | Value::Sequence(_)),
                        "cannot access index {self} in this YAML value"
                    );
                }
            }
        }
    }

    fn map_get<'v>(&self, mapping: &'v Mapping) -> Option<&'v Value> {
        Value::from(*self).map_get(mapping)
    }

    fn map_get_mut<'v>(&self, mapping: &'v mut Mapping) -> Option<&'v mut Value> {
        Value::from(*self).map_get_mut(mapping)
    }

    fn map_swap_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        Value::from(*self).map_swap_remove(mapping)
    }

    fn map_shift_remove(&self, mapping: &mut Mapping) -> Option<(Value, Value)> {
        Value::from(*self).map_shift_remove(mapping)
    }
}

impl<I> ops::Index<I> for Value
where
    I: Index,
{
    type Output = Value;

    fn index(&self, index: I) -> &Self::Output {
        static NULL: Value = Value::Null;
        index.index_into(self).unwrap_or(&NULL)
    }
}

impl<I> ops::IndexMut<I> for Value
where
    I: Index,
{
    fn index_mut(&mut self, index: I) -> &mut Self::Output {
        index.index_or_insert(self)
    }
}
