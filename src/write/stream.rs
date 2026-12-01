//! Multi-document YAML stream serialization.

#[cfg(any(feature = "alloc", feature = "std"))]
use serde::Serialize;

#[cfg(any(feature = "alloc", feature = "std"))]
use crate::error::Error;
#[cfg(any(feature = "alloc", feature = "std"))]
use crate::options::WriteOptions;

#[cfg(feature = "alloc")]
use alloc::{string::String, vec::Vec};

/// Serialize any number of documents to an I/O writer.
///
/// Each call to [`serialize`](Self::serialize) writes one complete document.
/// Later documents receive an explicit `---` marker. Different calls may use
/// different Rust types.
#[cfg(feature = "std")]
pub struct StreamSerializer<W> {
    writer: W,
    options: WriteOptions,
    documents: usize,
}

#[cfg(feature = "std")]
impl<W: std::io::Write> StreamSerializer<W> {
    /// Create a stream serializer with default options.
    pub fn new(writer: W) -> Self {
        Self::with_options(writer, WriteOptions::default())
    }

    /// Create a stream serializer with explicit options.
    pub fn with_options(writer: W, options: WriteOptions) -> Self {
        Self {
            writer,
            options,
            documents: 0,
        }
    }

    /// Append one document to the stream.
    pub fn serialize<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        if self.documents != 0 {
            self.writer.write_all(b"---\n").map_err(Error::from)?;
        }
        super::to_writer_with(&mut self.writer, value, self.options)?;
        self.documents += 1;
        Ok(())
    }

    /// Number of documents written so far.
    pub const fn len(&self) -> usize {
        self.documents
    }

    /// Whether no documents have been written.
    pub const fn is_empty(&self) -> bool {
        self.documents == 0
    }

    /// Recover the underlying writer.
    pub fn into_inner(self) -> W {
        self.writer
    }
}

/// Serialize same-type values as a YAML stream.
#[cfg(feature = "alloc")]
pub fn to_vec_stream<'a, T, I>(values: I) -> Result<Vec<u8>, Error>
where
    T: Serialize + ?Sized + 'a,
    I: IntoIterator<Item = &'a T>,
{
    to_vec_stream_with(values, WriteOptions::default())
}

/// Serialize same-type values as a YAML stream with explicit options.
#[cfg(feature = "alloc")]
pub fn to_vec_stream_with<'a, T, I>(values: I, options: WriteOptions) -> Result<Vec<u8>, Error>
where
    T: Serialize + ?Sized + 'a,
    I: IntoIterator<Item = &'a T>,
{
    let mut output = Vec::new();
    for (index, value) in values.into_iter().enumerate() {
        if index != 0 {
            output.extend_from_slice(b"---\n");
        }
        output.extend_from_slice(&super::to_vec_with(value, options)?);
    }
    Ok(output)
}

/// Serialize same-type values as a UTF-8 YAML stream.
#[cfg(feature = "alloc")]
pub fn to_string_stream<'a, T, I>(values: I) -> Result<String, Error>
where
    T: Serialize + ?Sized + 'a,
    I: IntoIterator<Item = &'a T>,
{
    to_string_stream_with(values, WriteOptions::default())
}

/// Serialize same-type values as a UTF-8 YAML stream with explicit options.
#[cfg(feature = "alloc")]
pub fn to_string_stream_with<'a, T, I>(values: I, options: WriteOptions) -> Result<String, Error>
where
    T: Serialize + ?Sized + 'a,
    I: IntoIterator<Item = &'a T>,
{
    String::from_utf8(to_vec_stream_with(values, options)?)
        .map_err(|_| Error::new(crate::error::ErrorKind::InvalidUtf8))
}
