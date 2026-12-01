//! Dependency-free, fixed-capacity base64 for YAML `!!binary` scalars.

use core::fmt;

/// A base64 encoding or decoding failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base64Error {
    /// The input contains a byte outside the base64 alphabet.
    InvalidByte {
        /// Invalid input byte.
        byte: u8,
        /// Byte offset in the input.
        index: usize,
    },
    /// The encoded length is not a multiple of four.
    InvalidLength,
    /// Padding is misplaced or has the wrong length.
    InvalidPadding,
    /// Unused bits in the final quantum are not zero.
    NonZeroPaddingBits,
    /// The caller-provided output is too short.
    OutputTooSmall {
        /// Required output capacity.
        required: usize,
    },
}

impl fmt::Display for Base64Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidByte { byte, index } => {
                write!(f, "invalid base64 byte 0x{byte:02x} at offset {index}")
            }
            Self::InvalidLength => f.write_str("invalid base64 length"),
            Self::InvalidPadding => f.write_str("invalid base64 padding"),
            Self::NonZeroPaddingBits => f.write_str("non-zero base64 padding bits"),
            Self::OutputTooSmall { required } => {
                write!(f, "base64 output requires {required} bytes")
            }
        }
    }
}

impl core::error::Error for Base64Error {}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Exact encoded capacity required for `input_len` bytes.
pub const fn encoded_len(input_len: usize) -> usize {
    input_len.div_ceil(3) * 4
}

/// Encode into caller-provided storage and return the initialized prefix.
pub fn encode<'a>(input: &[u8], output: &'a mut [u8]) -> Result<&'a [u8], Base64Error> {
    let required = encoded_len(input.len());
    if output.len() < required {
        return Err(Base64Error::OutputTooSmall { required });
    }
    let mut src = 0;
    let mut dst = 0;
    while src + 3 <= input.len() {
        let n = (u32::from(input[src]) << 16)
            | (u32::from(input[src + 1]) << 8)
            | u32::from(input[src + 2]);
        output[dst] = ALPHABET[((n >> 18) & 63) as usize];
        output[dst + 1] = ALPHABET[((n >> 12) & 63) as usize];
        output[dst + 2] = ALPHABET[((n >> 6) & 63) as usize];
        output[dst + 3] = ALPHABET[(n & 63) as usize];
        src += 3;
        dst += 4;
    }
    match input.len() - src {
        1 => {
            let n = u32::from(input[src]) << 16;
            output[dst] = ALPHABET[((n >> 18) & 63) as usize];
            output[dst + 1] = ALPHABET[((n >> 12) & 63) as usize];
            output[dst + 2] = b'=';
            output[dst + 3] = b'=';
        }
        2 => {
            let n = (u32::from(input[src]) << 16) | (u32::from(input[src + 1]) << 8);
            output[dst] = ALPHABET[((n >> 18) & 63) as usize];
            output[dst + 1] = ALPHABET[((n >> 12) & 63) as usize];
            output[dst + 2] = ALPHABET[((n >> 6) & 63) as usize];
            output[dst + 3] = b'=';
        }
        _ => {}
    }
    Ok(&output[..required])
}

fn decode_digit(byte: u8, index: usize) -> Result<u8, Base64Error> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(Base64Error::InvalidByte { byte, index }),
    }
}

/// Decode canonical padded base64, ignoring YAML whitespace.
///
/// The decoded bytes are written into `output`; its initialized prefix is
/// returned. Invalid padding and non-zero unused bits are rejected.
pub fn decode<'a>(input: &[u8], output: &'a mut [u8]) -> Result<&'a [u8], Base64Error> {
    let mut useful = 0;
    let mut padding = 0;
    let mut seen_padding = false;
    for (index, &byte) in input.iter().enumerate() {
        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            continue;
        }
        useful += 1;
        if byte == b'=' {
            seen_padding = true;
            padding += 1;
            if padding > 2 {
                return Err(Base64Error::InvalidPadding);
            }
        } else {
            if seen_padding {
                return Err(Base64Error::InvalidPadding);
            }
            decode_digit(byte, index)?;
        }
    }
    if useful == 0 {
        return Ok(&output[..0]);
    }
    if useful % 4 != 0 {
        return Err(Base64Error::InvalidLength);
    }
    if padding > 0 {
        let last = input
            .iter()
            .rposition(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
            .ok_or(Base64Error::InvalidPadding)?;
        let expected = if input[last] == b'=' { padding } else { 0 };
        if expected != padding {
            return Err(Base64Error::InvalidPadding);
        }
    }
    let required = useful / 4 * 3 - padding;
    if output.len() < required {
        return Err(Base64Error::OutputTooSmall { required });
    }
    let mut quantum = [0u8; 4];
    let mut qlen = 0;
    let mut out = 0;
    for (index, &byte) in input.iter().enumerate() {
        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            continue;
        }
        quantum[qlen] = if byte == b'=' {
            0
        } else {
            decode_digit(byte, index)?
        };
        qlen += 1;
        if qlen != 4 {
            continue;
        }
        let remaining = useful - (out / 3 * 4);
        let pad = if remaining == 4 { padding } else { 0 };
        if pad == 1 && quantum[2] & 0x03 != 0 || pad == 2 && quantum[1] & 0x0f != 0 {
            return Err(Base64Error::NonZeroPaddingBits);
        }
        let n = (u32::from(quantum[0]) << 18)
            | (u32::from(quantum[1]) << 12)
            | (u32::from(quantum[2]) << 6)
            | u32::from(quantum[3]);
        if out < required {
            output[out] = (n >> 16) as u8;
            out += 1;
        }
        if out < required {
            output[out] = (n >> 8) as u8;
            out += 1;
        }
        if out < required {
            output[out] = n as u8;
            out += 1;
        }
        qlen = 0;
    }
    Ok(&output[..required])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn rfc_4648_vectors() {
        for (plain, encoded) in [
            (&b""[..], &b""[..]),
            (b"f", b"Zg=="),
            (b"fo", b"Zm8="),
            (b"foo", b"Zm9v"),
            (b"foob", b"Zm9vYg=="),
            (b"fooba", b"Zm9vYmE="),
            (b"foobar", b"Zm9vYmFy"),
        ] {
            let mut buffer = [0; 32];
            assert_eq!(encode(plain, &mut buffer), Ok(encoded));
            assert_eq!(decode(encoded, &mut buffer), Ok(plain));
        }
    }

    #[test]
    fn whitespace_and_capacity() {
        let mut output = [0; 3];
        assert_eq!(decode(b" Zm\n9v ", &mut output), Ok(&b"foo"[..]));
        assert_eq!(
            decode(b"Zm9v", &mut output[..2]),
            Err(Base64Error::OutputTooSmall { required: 3 })
        );
        assert_eq!(encoded_len(4), 8);
    }

    #[test]
    fn varied_lengths_round_trip() {
        let mut input = [0u8; 64];
        for (index, byte) in input.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(37);
        }
        let mut encoded = [0u8; 88];
        let mut decoded = [0u8; 64];
        for len in 0..=input.len() {
            let text = encode(&input[..len], &mut encoded).unwrap();
            assert_eq!(decode(text, &mut decoded), Ok(&input[..len]));
        }
    }

    #[test]
    fn malformed_input_is_rejected() {
        let mut output = [0; 8];
        assert!(matches!(
            decode(b"AA*A", &mut output),
            Err(Base64Error::InvalidByte { .. })
        ));
        assert_eq!(decode(b"AAA", &mut output), Err(Base64Error::InvalidLength));
        assert_eq!(
            decode(b"AA=A", &mut output),
            Err(Base64Error::InvalidPadding)
        );
        assert_eq!(
            decode(b"AB==", &mut output),
            Err(Base64Error::NonZeroPaddingBits)
        );
        assert_eq!(
            decode(b"AAB=", &mut output),
            Err(Base64Error::NonZeroPaddingBits)
        );
    }
}
