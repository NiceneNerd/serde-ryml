//! Indexing for borrowed YAML values.

use core::fmt::Debug;
use core::ops;

use alloc::borrow::ToOwned;
use alloc::string::String;

use super::{BorrowedMapping, BorrowedValue};

mod private {
    use super::{BorrowedValue, String};

    pub trait Sealed {}

    impl Sealed for BorrowedValue<'_> {}
    impl Sealed for str {}
    impl Sealed for String {}
    impl Sealed for usize {}
    impl<T: ?Sized> Sealed for &T {}
}

/// A type which can index into a [`BorrowedValue`] or [`BorrowedMapping`]
/// with the same document lifetime.
pub trait BorrowedIndex<'de>: private::Sealed {
    #[doc(hidden)]
    fn index_into<'v>(&self, value: &'v BorrowedValue<'de>) -> Option<&'v BorrowedValue<'de>>;
    #[doc(hidden)]
    fn index_into_mut<'v>(
        &self,
        value: &'v mut BorrowedValue<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>>;
    #[doc(hidden)]
    fn index_or_insert<'v>(&self, value: &'v mut BorrowedValue<'de>) -> &'v mut BorrowedValue<'de>;
    #[doc(hidden)]
    fn map_get<'v>(&self, mapping: &'v BorrowedMapping<'de>) -> Option<&'v BorrowedValue<'de>>;
    #[doc(hidden)]
    fn map_get_mut<'v>(
        &self,
        mapping: &'v mut BorrowedMapping<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>>;
    #[doc(hidden)]
    fn map_swap_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)>;
    #[doc(hidden)]
    fn map_shift_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)>;
}

fn index_or_insert_mapping<'v, 'de, I>(
    index: &I,
    value: &'v mut BorrowedValue<'de>,
) -> &'v mut BorrowedValue<'de>
where
    I: ?Sized + BorrowedIndex<'de> + ToOwned + Debug,
    BorrowedValue<'de>: From<I::Owned>,
{
    if value.is_null() {
        *value = BorrowedValue::Mapping(BorrowedMapping::new());
    }
    let mut current = value;
    loop {
        match current {
            BorrowedValue::Mapping(mapping) => {
                return mapping
                    .entry(index.to_owned().into())
                    .or_insert(BorrowedValue::Null);
            }
            BorrowedValue::Tagged(tagged) => current = &mut tagged.value,
            _ => {
                assert!(
                    matches!(current, BorrowedValue::Mapping(_)),
                    "cannot access key {index:?} in this YAML value"
                );
            }
        }
    }
}

impl<'de> BorrowedIndex<'de> for BorrowedValue<'de> {
    fn index_into<'v>(&self, value: &'v BorrowedValue<'de>) -> Option<&'v BorrowedValue<'de>> {
        self.map_get(value.as_mapping()?)
    }

    fn index_into_mut<'v>(
        &self,
        value: &'v mut BorrowedValue<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        self.map_get_mut(value.as_mapping_mut()?)
    }

    fn index_or_insert<'v>(&self, value: &'v mut BorrowedValue<'de>) -> &'v mut BorrowedValue<'de> {
        index_or_insert_mapping(self, value)
    }

    fn map_get<'v>(&self, mapping: &'v BorrowedMapping<'de>) -> Option<&'v BorrowedValue<'de>> {
        let index = mapping.position(self)?;
        Some(&mapping.entries[index].1)
    }

    fn map_get_mut<'v>(
        &self,
        mapping: &'v mut BorrowedMapping<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        let index = mapping.position(self)?;
        Some(&mut mapping.entries[index].1)
    }

    fn map_swap_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        let index = mapping.position(self)?;
        Some(mapping.entries.swap_remove(index))
    }

    fn map_shift_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        let index = mapping.position(self)?;
        Some(mapping.entries.remove(index))
    }
}

impl<'de> BorrowedIndex<'de> for str {
    fn index_into<'v>(&self, value: &'v BorrowedValue<'de>) -> Option<&'v BorrowedValue<'de>> {
        self.map_get(value.as_mapping()?)
    }

    fn index_into_mut<'v>(
        &self,
        value: &'v mut BorrowedValue<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        self.map_get_mut(value.as_mapping_mut()?)
    }

    fn index_or_insert<'v>(&self, value: &'v mut BorrowedValue<'de>) -> &'v mut BorrowedValue<'de> {
        index_or_insert_mapping(self, value)
    }

    fn map_get<'v>(&self, mapping: &'v BorrowedMapping<'de>) -> Option<&'v BorrowedValue<'de>> {
        mapping
            .entries
            .iter()
            .find(|(key, _)| key.as_str() == Some(self))
            .map(|(_, value)| value)
    }

    fn map_get_mut<'v>(
        &self,
        mapping: &'v mut BorrowedMapping<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        mapping
            .entries
            .iter_mut()
            .find(|(key, _)| key.as_str() == Some(self))
            .map(|(_, value)| value)
    }

    fn map_swap_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        let index = mapping
            .entries
            .iter()
            .position(|(key, _)| key.as_str() == Some(self))?;
        Some(mapping.entries.swap_remove(index))
    }

    fn map_shift_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        let index = mapping
            .entries
            .iter()
            .position(|(key, _)| key.as_str() == Some(self))?;
        Some(mapping.entries.remove(index))
    }
}

impl<'de> BorrowedIndex<'de> for String {
    fn index_into<'v>(&self, value: &'v BorrowedValue<'de>) -> Option<&'v BorrowedValue<'de>> {
        self.as_str().index_into(value)
    }

    fn index_into_mut<'v>(
        &self,
        value: &'v mut BorrowedValue<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        self.as_str().index_into_mut(value)
    }

    fn index_or_insert<'v>(&self, value: &'v mut BorrowedValue<'de>) -> &'v mut BorrowedValue<'de> {
        self.as_str().index_or_insert(value)
    }

    fn map_get<'v>(&self, mapping: &'v BorrowedMapping<'de>) -> Option<&'v BorrowedValue<'de>> {
        self.as_str().map_get(mapping)
    }

    fn map_get_mut<'v>(
        &self,
        mapping: &'v mut BorrowedMapping<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        self.as_str().map_get_mut(mapping)
    }

    fn map_swap_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        self.as_str().map_swap_remove(mapping)
    }

    fn map_shift_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        self.as_str().map_shift_remove(mapping)
    }
}

impl<'de, T> BorrowedIndex<'de> for &T
where
    T: ?Sized + BorrowedIndex<'de>,
{
    fn index_into<'v>(&self, value: &'v BorrowedValue<'de>) -> Option<&'v BorrowedValue<'de>> {
        (**self).index_into(value)
    }

    fn index_into_mut<'v>(
        &self,
        value: &'v mut BorrowedValue<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        (**self).index_into_mut(value)
    }

    fn index_or_insert<'v>(&self, value: &'v mut BorrowedValue<'de>) -> &'v mut BorrowedValue<'de> {
        (**self).index_or_insert(value)
    }

    fn map_get<'v>(&self, mapping: &'v BorrowedMapping<'de>) -> Option<&'v BorrowedValue<'de>> {
        (**self).map_get(mapping)
    }

    fn map_get_mut<'v>(
        &self,
        mapping: &'v mut BorrowedMapping<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        (**self).map_get_mut(mapping)
    }

    fn map_swap_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        (**self).map_swap_remove(mapping)
    }

    fn map_shift_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        (**self).map_shift_remove(mapping)
    }
}

impl<'de> BorrowedIndex<'de> for usize {
    fn index_into<'v>(&self, value: &'v BorrowedValue<'de>) -> Option<&'v BorrowedValue<'de>> {
        match value.untag_ref() {
            BorrowedValue::Sequence(sequence) => sequence.get(*self),
            BorrowedValue::Mapping(mapping) => self.map_get(mapping),
            _ => None,
        }
    }

    fn index_into_mut<'v>(
        &self,
        value: &'v mut BorrowedValue<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        match value.untag_mut() {
            BorrowedValue::Sequence(sequence) => sequence.get_mut(*self),
            BorrowedValue::Mapping(mapping) => self.map_get_mut(mapping),
            _ => None,
        }
    }

    fn index_or_insert<'v>(&self, value: &'v mut BorrowedValue<'de>) -> &'v mut BorrowedValue<'de> {
        let mut current = value;
        loop {
            match current {
                BorrowedValue::Sequence(sequence) => {
                    let len = sequence.len();
                    assert!(
                        *self < len,
                        "cannot access index {self} of YAML sequence of length {len}"
                    );
                    return &mut sequence[*self];
                }
                BorrowedValue::Mapping(mapping) => {
                    return mapping.entry((*self).into()).or_insert(BorrowedValue::Null);
                }
                BorrowedValue::Tagged(tagged) => current = &mut tagged.value,
                _ => {
                    assert!(
                        matches!(
                            current,
                            BorrowedValue::Mapping(_) | BorrowedValue::Sequence(_)
                        ),
                        "cannot access index {self} in this YAML value"
                    );
                }
            }
        }
    }

    fn map_get<'v>(&self, mapping: &'v BorrowedMapping<'de>) -> Option<&'v BorrowedValue<'de>> {
        BorrowedValue::from(*self).map_get(mapping)
    }

    fn map_get_mut<'v>(
        &self,
        mapping: &'v mut BorrowedMapping<'de>,
    ) -> Option<&'v mut BorrowedValue<'de>> {
        BorrowedValue::from(*self).map_get_mut(mapping)
    }

    fn map_swap_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        BorrowedValue::from(*self).map_swap_remove(mapping)
    }

    fn map_shift_remove(
        &self,
        mapping: &mut BorrowedMapping<'de>,
    ) -> Option<(BorrowedValue<'de>, BorrowedValue<'de>)> {
        BorrowedValue::from(*self).map_shift_remove(mapping)
    }
}

impl<'de, I> ops::Index<I> for BorrowedValue<'de>
where
    I: BorrowedIndex<'de>,
{
    type Output = BorrowedValue<'de>;

    fn index(&self, index: I) -> &Self::Output {
        static NULL: BorrowedValue = BorrowedValue::Null;
        index.index_into(self).unwrap_or(&NULL)
    }
}

impl<'de, I> ops::IndexMut<I> for BorrowedValue<'de>
where
    I: BorrowedIndex<'de>,
{
    fn index_mut(&mut self, index: I) -> &mut Self::Output {
        index.index_or_insert(self)
    }
}
