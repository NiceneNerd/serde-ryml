//! Caller-provided bump storage for allocation-free operations.

use ryml::{CapacityError, Resource};

/// A fixed-capacity bump buffer.
///
/// Allocations are never individually freed. Splitting the remaining slice
/// safely gives each allocation the backing buffer's full lifetime, allowing
/// multiple decoded values to borrow from one `Scratch` simultaneously.
#[derive(Debug)]
pub struct Scratch<'buf> {
    remaining: &'buf mut [u8],
    used: usize,
}

impl<'buf> Scratch<'buf> {
    /// Borrow a caller-provided byte buffer.
    pub fn new(buffer: &'buf mut [u8]) -> Self {
        Self {
            remaining: buffer,
            used: 0,
        }
    }

    /// Total capacity originally supplied.
    pub const fn capacity(&self) -> usize {
        self.remaining.len() + self.used
    }

    /// Bytes still available.
    pub const fn remaining(&self) -> usize {
        self.remaining.len()
    }

    /// Bytes already allocated.
    pub const fn used(&self) -> usize {
        self.used
    }

    /// Allocate `len` bytes with the backing buffer's lifetime.
    pub fn allocate(&mut self, len: usize) -> Result<&'buf mut [u8], CapacityError> {
        if self.remaining.len() < len {
            return Err(CapacityError {
                resource: Resource::Scratch,
                required: Some(self.used.saturating_add(len)),
            });
        }
        let remaining = core::mem::take(&mut self.remaining);
        let (allocation, tail) = remaining.split_at_mut(len);
        self.remaining = tail;
        self.used += len;
        Ok(allocation)
    }

    /// Use all remaining bytes temporarily, then retain only the initialized
    /// prefix as consumed scratch. The result must not borrow the buffer.
    pub(crate) fn with_temporary<R>(
        &mut self,
        operation: impl FnOnce(&mut [u8]) -> Result<(usize, R), crate::error::Error>,
    ) -> Result<R, crate::error::Error> {
        let buffer = core::mem::take(&mut self.remaining);
        match operation(&mut *buffer) {
            Ok((used, result)) if used <= buffer.len() => {
                let (_, tail) = buffer.split_at_mut(used);
                self.remaining = tail;
                self.used += used;
                Ok(result)
            }
            Ok(_) => {
                self.remaining = buffer;
                Err(crate::error::Error::new(crate::error::ErrorKind::Capacity(
                    CapacityError {
                        resource: Resource::Scratch,
                        required: None,
                    },
                )))
            }
            Err(error) => {
                self.remaining = buffer;
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::Scratch;

    #[test]
    fn allocations_coexist_and_borrow_the_original_buffer() {
        let mut bytes = [0; 8];
        let mut scratch = Scratch::new(&mut bytes);
        let first = scratch.allocate(3).unwrap();
        first.copy_from_slice(b"one");
        let second = scratch.allocate(5).unwrap();
        second.copy_from_slice(b"three");
        assert_eq!(first, b"one");
        assert_eq!(second, b"three");
        assert_eq!(scratch.used(), 8);
        assert_eq!(scratch.remaining(), 0);
        assert_eq!(scratch.capacity(), 8);
        assert!(scratch.allocate(1).is_err());
    }
}
