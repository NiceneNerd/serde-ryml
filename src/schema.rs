//! YAML Core Schema recognition and checked scalar conversion.

use core::fmt;

use crate::options::Profile;

/// A standard YAML scalar tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StandardTag {
    Null,
    Bool,
    Int,
    Float,
    Str,
    Binary,
    Seq,
    Map,
}

/// A scalar classified without allocating or validating its string UTF-8.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScalarValue<'a> {
    Null,
    Bool(bool),
    I64(i64),
    U64(u64),
    I128(i128),
    U128(u128),
    F64(f64),
    Str(&'a [u8]),
}

/// A checked scalar conversion failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarError {
    /// Decoded scalar text is not valid UTF-8.
    InvalidUtf8,
    /// The scalar is not a YAML null.
    InvalidNull,
    /// The scalar is not a YAML boolean.
    InvalidBool,
    /// The scalar is not an integer in the active profile.
    InvalidInteger,
    /// The integer is outside the requested type's range.
    IntegerOverflow,
    /// The scalar is not a floating-point number.
    InvalidFloat,
    /// A finite literal overflows the requested floating-point type.
    FloatOverflow,
    /// Strict string deserialization received another scalar type.
    ExpectedString,
}

impl fmt::Display for ScalarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidUtf8 => "scalar text is not valid UTF-8",
            Self::InvalidNull => "expected a YAML null",
            Self::InvalidBool => "expected true or false",
            Self::InvalidInteger => "expected an integer in the active YAML profile",
            Self::IntegerOverflow => "integer is outside the requested range",
            Self::InvalidFloat => "expected a floating-point number",
            Self::FloatOverflow => "finite float literal overflows the requested type",
            Self::ExpectedString => "expected a YAML string",
        })
    }
}

impl core::error::Error for ScalarError {}

pub(crate) fn standard_tag(tag: &[u8]) -> Option<Option<StandardTag>> {
    let tag = match tag {
        [b'<', rest @ .., b'>'] => rest,
        _ => tag,
    };
    let name = if let Some(name) = tag.strip_prefix(b"!!") {
        name
    } else {
        tag.strip_prefix(b"tag:yaml.org,2002:")?
    };
    Some(match name {
        b"null" => Some(StandardTag::Null),
        b"bool" => Some(StandardTag::Bool),
        b"int" => Some(StandardTag::Int),
        b"float" => Some(StandardTag::Float),
        b"str" => Some(StandardTag::Str),
        b"binary" => Some(StandardTag::Binary),
        b"seq" => Some(StandardTag::Seq),
        b"map" => Some(StandardTag::Map),
        _ => None,
    })
}

fn null(input: &[u8]) -> bool {
    matches!(input, b"" | b"~" | b"null" | b"Null" | b"NULL")
}

fn boolean(input: &[u8]) -> Option<bool> {
    match input {
        b"true" | b"True" | b"TRUE" => Some(true),
        b"false" | b"False" | b"FALSE" => Some(false),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Integer {
    negative: bool,
    radix: u32,
    digits_start: usize,
}

fn integer_syntax(input: &[u8], profile: Profile) -> Option<Integer> {
    let negative = input.first() == Some(&b'-');
    let unsigned = if input.first().is_some_and(|b| matches!(b, b'+' | b'-')) {
        &input[1..]
    } else {
        input
    };
    if unsigned.is_empty() {
        return None;
    }
    let (radix, digits) = if let Some(digits) = unsigned.strip_prefix(b"0x") {
        (16, digits)
    } else if let Some(digits) = unsigned.strip_prefix(b"0o") {
        (8, digits)
    } else if let Some(digits) = unsigned.strip_prefix(b"0b") {
        if profile == Profile::Core {
            return None;
        }
        (2, digits)
    } else {
        if profile == Profile::SerdeYaml
            && unsigned.len() > 1
            && unsigned[0] == b'0'
            && unsigned[1].is_ascii_digit()
        {
            return None;
        }
        (10, unsigned)
    };
    if digits.is_empty() || !digits.iter().all(|b| char::from(*b).is_digit(radix)) {
        return None;
    }
    let digits_start = input.len() - digits.len();
    Some(Integer {
        negative,
        radix,
        digits_start,
    })
}

fn parse_i128(input: &[u8], syntax: Integer) -> Result<i128, ScalarError> {
    let magnitude = parse_u128_magnitude(input, syntax)?;
    if syntax.negative {
        let minimum_magnitude = (i128::MAX as u128) + 1;
        if magnitude == minimum_magnitude {
            Ok(i128::MIN)
        } else {
            let value = i128::try_from(magnitude).map_err(|_| ScalarError::IntegerOverflow)?;
            Ok(-value)
        }
    } else {
        i128::try_from(magnitude).map_err(|_| ScalarError::IntegerOverflow)
    }
}

fn parse_u128_magnitude(input: &[u8], syntax: Integer) -> Result<u128, ScalarError> {
    let text = core::str::from_utf8(input).map_err(|_| ScalarError::InvalidUtf8)?;
    u128::from_str_radix(&text[syntax.digits_start..], syntax.radix).map_err(|err| {
        match err.kind() {
            core::num::IntErrorKind::PosOverflow | core::num::IntErrorKind::NegOverflow => {
                ScalarError::IntegerOverflow
            }
            _ => ScalarError::InvalidInteger,
        }
    })
}

fn parse_u128(input: &[u8], syntax: Integer) -> Result<u128, ScalarError> {
    if syntax.negative {
        return Err(ScalarError::IntegerOverflow);
    }
    let text = core::str::from_utf8(input).map_err(|_| ScalarError::InvalidUtf8)?;
    u128::from_str_radix(&text[syntax.digits_start..], syntax.radix).map_err(|err| {
        match err.kind() {
            core::num::IntErrorKind::PosOverflow | core::num::IntErrorKind::NegOverflow => {
                ScalarError::IntegerOverflow
            }
            _ => ScalarError::InvalidInteger,
        }
    })
}

pub(crate) fn signed(
    input: &[u8],
    profile: Profile,
    quoted: bool,
    tag: Option<StandardTag>,
) -> Result<i128, ScalarError> {
    if quoted && tag != Some(StandardTag::Int) {
        return Err(ScalarError::InvalidInteger);
    }
    if let Some(tag) = tag {
        if tag != StandardTag::Int {
            return Err(ScalarError::InvalidInteger);
        }
    }
    let syntax = integer_syntax(input, profile).ok_or(ScalarError::InvalidInteger)?;
    parse_i128(input, syntax)
}

pub(crate) fn unsigned(
    input: &[u8],
    profile: Profile,
    quoted: bool,
    tag: Option<StandardTag>,
) -> Result<u128, ScalarError> {
    if quoted && tag != Some(StandardTag::Int) {
        return Err(ScalarError::InvalidInteger);
    }
    if let Some(tag) = tag {
        if tag != StandardTag::Int {
            return Err(ScalarError::InvalidInteger);
        }
    }
    let syntax = integer_syntax(input, profile).ok_or(ScalarError::InvalidInteger)?;
    parse_u128(input, syntax)
}

fn special_float(input: &[u8]) -> Option<f64> {
    match input {
        b".inf" | b".Inf" | b".INF" | b"+.inf" | b"+.Inf" | b"+.INF" => Some(f64::INFINITY),
        b"-.inf" | b"-.Inf" | b"-.INF" => Some(f64::NEG_INFINITY),
        b".nan" | b".NaN" | b".NAN" => Some(f64::NAN),
        _ => None,
    }
}

fn float_syntax(input: &[u8]) -> bool {
    if special_float(input).is_some() {
        return true;
    }
    let mut i = usize::from(input.first().is_some_and(|b| matches!(b, b'+' | b'-')));
    let before = i;
    while input.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let whole_digits = i - before;
    let mut fraction_digits = 0;
    let mut has_dot = false;
    if input.get(i) == Some(&b'.') {
        has_dot = true;
        i += 1;
        let start = i;
        while input.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        fraction_digits = i - start;
    }
    if whole_digits == 0 && (!has_dot || fraction_digits == 0) {
        return false;
    }
    let mut has_exponent = false;
    if input.get(i).is_some_and(|b| matches!(b, b'e' | b'E')) {
        has_exponent = true;
        i += 1;
        if input.get(i).is_some_and(|b| matches!(b, b'+' | b'-')) {
            i += 1;
        }
        let start = i;
        while input.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == input.len() && (has_dot || has_exponent)
}

pub(crate) fn float64(
    input: &[u8],
    quoted: bool,
    tag: Option<StandardTag>,
) -> Result<f64, ScalarError> {
    if quoted && tag != Some(StandardTag::Float) {
        return Err(ScalarError::InvalidFloat);
    }
    if let Some(tag) = tag {
        if tag != StandardTag::Float {
            return Err(ScalarError::InvalidFloat);
        }
    } else if !float_syntax(input) {
        return Err(ScalarError::InvalidFloat);
    }
    if let Some(value) = special_float(input) {
        return Ok(value);
    }
    let text = core::str::from_utf8(input).map_err(|_| ScalarError::InvalidUtf8)?;
    let value = text.parse::<f64>().map_err(|_| ScalarError::InvalidFloat)?;
    if value.is_infinite() {
        Err(ScalarError::FloatOverflow)
    } else {
        Ok(value)
    }
}

pub(crate) fn float32(
    input: &[u8],
    quoted: bool,
    tag: Option<StandardTag>,
) -> Result<f32, ScalarError> {
    if quoted && tag != Some(StandardTag::Float) {
        return Err(ScalarError::InvalidFloat);
    }
    if let Some(tag) = tag {
        if tag != StandardTag::Float {
            return Err(ScalarError::InvalidFloat);
        }
    } else if !float_syntax(input) {
        return Err(ScalarError::InvalidFloat);
    }
    if let Some(value) = special_float(input) {
        return Ok(value as f32);
    }
    let text = core::str::from_utf8(input).map_err(|_| ScalarError::InvalidUtf8)?;
    let value = text.parse::<f32>().map_err(|_| ScalarError::InvalidFloat)?;
    if value.is_infinite() {
        Err(ScalarError::FloatOverflow)
    } else {
        Ok(value)
    }
}

pub(crate) fn resolve(
    input: &[u8],
    profile: Profile,
    quoted: bool,
    tag: Option<StandardTag>,
) -> Result<ScalarValue<'_>, ScalarError> {
    if let Some(tag) = tag {
        return match tag {
            StandardTag::Null => {
                if null(input) {
                    Ok(ScalarValue::Null)
                } else {
                    Err(ScalarError::InvalidNull)
                }
            }
            StandardTag::Bool => boolean(input)
                .map(ScalarValue::Bool)
                .ok_or(ScalarError::InvalidBool),
            StandardTag::Int => {
                if input.first() == Some(&b'-') {
                    let value = signed(input, profile, quoted, Some(tag))?;
                    if let Ok(value) = i64::try_from(value) {
                        Ok(ScalarValue::I64(value))
                    } else {
                        Ok(ScalarValue::I128(value))
                    }
                } else {
                    let value = unsigned(input, profile, quoted, Some(tag))?;
                    if profile == Profile::Core {
                        if let Ok(value) = i64::try_from(value) {
                            Ok(ScalarValue::I64(value))
                        } else if let Ok(value) = u64::try_from(value) {
                            Ok(ScalarValue::U64(value))
                        } else {
                            Ok(ScalarValue::U128(value))
                        }
                    } else if let Ok(value) = u64::try_from(value) {
                        Ok(ScalarValue::U64(value))
                    } else {
                        Ok(ScalarValue::U128(value))
                    }
                }
            }
            StandardTag::Float => float64(input, quoted, Some(tag)).map(ScalarValue::F64),
            StandardTag::Str => Ok(ScalarValue::Str(input)),
            StandardTag::Binary | StandardTag::Seq | StandardTag::Map => {
                Ok(ScalarValue::Str(input))
            }
        };
    }
    if quoted {
        return Ok(ScalarValue::Str(input));
    }
    if null(input) {
        return Ok(ScalarValue::Null);
    }
    if let Some(value) = boolean(input) {
        return Ok(ScalarValue::Bool(value));
    }
    if let Some(syntax) = integer_syntax(input, profile) {
        if syntax.negative {
            let value = parse_i128(input, syntax)?;
            return if let Ok(value) = i64::try_from(value) {
                Ok(ScalarValue::I64(value))
            } else {
                Ok(ScalarValue::I128(value))
            };
        }
        let value = parse_u128(input, syntax)?;
        return if profile == Profile::SerdeYaml {
            if let Ok(value) = u64::try_from(value) {
                Ok(ScalarValue::U64(value))
            } else {
                Ok(ScalarValue::U128(value))
            }
        } else if let Ok(value) = i64::try_from(value) {
            Ok(ScalarValue::I64(value))
        } else if let Ok(value) = u64::try_from(value) {
            Ok(ScalarValue::U64(value))
        } else {
            Ok(ScalarValue::U128(value))
        };
    }
    if float_syntax(input) {
        return float64(input, false, None).map(ScalarValue::F64);
    }
    Ok(ScalarValue::Str(input))
}

pub(crate) fn string(
    input: &[u8],
    profile: Profile,
    quoted: bool,
    tag: Option<StandardTag>,
) -> Result<&str, ScalarError> {
    if profile == Profile::Core
        && tag != Some(StandardTag::Str)
        && !matches!(resolve(input, profile, quoted, tag)?, ScalarValue::Str(_))
    {
        return Err(ScalarError::ExpectedString);
    }
    core::str::from_utf8(input).map_err(|_| ScalarError::InvalidUtf8)
}

/// Whether a string must be quoted to remain a string under `profile`.
///
/// The syntax checks are dispatched on the first byte. Only a leading `~`,
/// `n`/`N`, `t`/`T`/`f`/`F` or a numeric character can begin a null,
/// boolean, integer or float spelling, so every other string skips four
/// scans of its bytes entirely.
pub(crate) fn string_requires_quotes(input: &str, profile: Profile) -> bool {
    let input = input.as_bytes();
    let Some(&first) = input.first() else {
        // The empty string is a null in YAML.
        return true;
    };
    match first {
        b'~' | b'n' | b'N' => null(input),
        b't' | b'T' | b'f' | b'F' => boolean(input).is_some(),
        b'0'..=b'9' | b'+' | b'-' | b'.' => {
            integer_syntax(input, profile).is_some() || float_syntax(input)
        }
        _ => false,
    }
}

/// Whether a byte can never appear raw in a YAML scalar: C0 controls other
/// than tab and newline, plus DEL.
pub(crate) fn is_forbidden_control(byte: u8) -> bool {
    (byte < 0x20 && !matches!(byte, b'\t' | b'\n')) || byte == 0x7F
}

/// Whether a string contains a character that must be escaped in a
/// double-quoted scalar: non-printable controls (C0 other than tab/newline,
/// DEL) and the Unicode line breaks NEL, LS and PS, which YAML 1.1 parsers
/// such as `serde_yaml` 0.9 treat as line breaks even though YAML 1.2 does
/// not.
pub(crate) fn needs_dquote_escape(s: &str) -> bool {
    s.chars().any(|c| {
        ((c as u32) < 0x20 && !matches!(c, '\t' | '\n'))
            || c == '\u{7f}'
            || matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}')
    })
}

/// Whether a single-line string can be emitted as a plain scalar in block
/// context and re-parsed as the same string by any YAML 1.2 parser.
pub(crate) fn plain_safe(s: &str) -> bool {
    const INDICATORS: &[u8] = b",[]{}#&*!|>'\"%@`";
    // `-`, `?` and `:` are indicators only when followed by whitespace, or
    // when the scalar is exactly that one character.
    const CONDITIONAL: &[u8] = b"-?:";
    let bytes = s.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if INDICATORS.contains(&first) || matches!(first, b' ' | b'\t') {
        return false;
    }
    if CONDITIONAL.contains(&first)
        && (bytes.len() == 1 || matches!(bytes.get(1), Some(b' ' | b'\t')))
    {
        return false;
    }
    // `...` and `---` at the start of a line are document markers; ryml's
    // emitter indents such plain scalars, which breaks multi-entry maps.
    if bytes.starts_with(b"...") || bytes.starts_with(b"---") {
        return false;
    }
    if matches!(bytes.last(), Some(b' ' | b'\t')) {
        return false;
    }
    if s.chars()
        .any(|c| matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}'))
    {
        return false;
    }
    for (i, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' || is_forbidden_control(byte) {
            return false;
        }
        // A trailing or spaced colon would end the plain scalar; a spaced
        // `#` would start a comment.
        if byte == b':' && (i + 1 == bytes.len() || bytes[i + 1] == b' ') {
            return false;
        }
        if byte == b'#' && i > 0 && bytes[i - 1] == b' ' {
            return false;
        }
    }
    true
}

/// Escape one character for a YAML 1.2 double-quoted scalar.
#[cfg(feature = "alloc")]
pub(crate) fn write_dquote_char<W: fmt::Write>(out: &mut W, c: char) -> fmt::Result {
    match c {
        '"' => out.write_str("\\\""),
        '\\' => out.write_str("\\\\"),
        '\0' => out.write_str("\\0"),
        '\u{7}' => out.write_str("\\a"),
        '\u{8}' => out.write_str("\\b"),
        '\t' => out.write_str("\\t"),
        '\n' => out.write_str("\\n"),
        '\u{b}' => out.write_str("\\v"),
        '\u{c}' => out.write_str("\\f"),
        '\r' => out.write_str("\\r"),
        '\u{1b}' => out.write_str("\\e"),
        '\u{7f}' => out.write_str("\\x7F"),
        '\u{85}' => out.write_str("\\N"),
        '\u{2028}' => out.write_str("\\L"),
        '\u{2029}' => out.write_str("\\P"),
        c if (c as u32) < 0x20 => {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            let byte = c as u8;
            out.write_str("\\x")?;
            out.write_char(HEX[usize::from(byte >> 4)] as char)?;
            out.write_char(HEX[usize::from(byte & 0xf)] as char)
        }
        c => out.write_char(c),
    }
}

/// Write `s` as a complete YAML 1.2 double-quoted scalar, escaping every
/// non-printable character.
#[cfg(feature = "alloc")]
pub(crate) fn write_dquote<W: fmt::Write>(out: &mut W, s: &str) -> fmt::Result {
    out.write_str("\"")?;
    for c in s.chars() {
        write_dquote_char(out, c)?;
    }
    out.write_str("\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_and_legacy_scalars_differ_deliberately() {
        assert_eq!(
            resolve(b"0b101", Profile::Core, false, None),
            Ok(ScalarValue::Str(b"0b101"))
        );
        assert_eq!(
            resolve(b"0b101", Profile::SerdeYaml, false, None),
            Ok(ScalarValue::U64(5))
        );
        assert_eq!(
            resolve(b"010", Profile::Core, false, None),
            Ok(ScalarValue::I64(10))
        );
        assert_eq!(
            resolve(b"010", Profile::SerdeYaml, false, None),
            Ok(ScalarValue::Str(b"010"))
        );
        assert_eq!(
            resolve(b"yes", Profile::Core, false, None),
            Ok(ScalarValue::Str(b"yes"))
        );
        assert_eq!(
            resolve(b"TRUE", Profile::Core, false, None),
            Ok(ScalarValue::Bool(true))
        );
    }

    #[test]
    fn tags_override_quoting() {
        assert_eq!(
            resolve(b"123", Profile::Core, true, Some(StandardTag::Int)),
            Ok(ScalarValue::I64(123))
        );
        assert_eq!(
            resolve(b"1", Profile::Core, false, Some(StandardTag::Float)),
            Ok(ScalarValue::F64(1.0))
        );
        assert_eq!(string(b"123", Profile::Core, true, None), Ok("123"));
        assert_eq!(
            string(b"123", Profile::Core, false, None),
            Err(ScalarError::ExpectedString)
        );
        assert_eq!(string(b"123", Profile::SerdeYaml, false, None), Ok("123"));
    }

    #[test]
    fn integer_boundaries_are_checked() {
        assert_eq!(
            resolve(
                b"-170141183460469231731687303715884105728",
                Profile::Core,
                false,
                None
            ),
            Ok(ScalarValue::I128(i128::MIN))
        );
        assert_eq!(
            resolve(
                b"340282366920938463463374607431768211455",
                Profile::Core,
                false,
                None
            ),
            Ok(ScalarValue::U128(u128::MAX))
        );
        assert_eq!(signed(b"-0x80", Profile::Core, false, None), Ok(-128));
        assert_eq!(
            resolve(
                b"340282366920938463463374607431768211455",
                Profile::Core,
                true,
                Some(StandardTag::Int)
            ),
            Ok(ScalarValue::U128(u128::MAX))
        );
        assert_eq!(
            unsigned(b"-1", Profile::Core, false, None),
            Err(ScalarError::IntegerOverflow)
        );
        assert!(matches!(
            resolve(
                b"340282366920938463463374607431768211456",
                Profile::Core,
                false,
                None
            ),
            Err(ScalarError::IntegerOverflow)
        ));
    }

    #[test]
    fn floats_require_yaml_syntax_and_reject_finite_overflow() {
        assert_eq!(
            resolve(b"1e3", Profile::Core, false, None),
            Ok(ScalarValue::F64(1000.0))
        );
        assert_eq!(
            resolve(b".5", Profile::Core, false, None),
            Ok(ScalarValue::F64(0.5))
        );
        assert_eq!(
            resolve(b"1.", Profile::Core, false, None),
            Ok(ScalarValue::F64(1.0))
        );
        assert_eq!(
            float64(b"1e9999", false, None),
            Err(ScalarError::FloatOverflow)
        );
        assert_eq!(
            float32(b"3.5e38", false, None),
            Err(ScalarError::FloatOverflow)
        );
        assert!(float64(b".nan", false, None).is_ok_and(f64::is_nan));
    }

    #[test]
    fn standard_tag_spellings_are_equivalent() {
        for tag in [
            &b"!!int"[..],
            &b"tag:yaml.org,2002:int"[..],
            &b"<tag:yaml.org,2002:int>"[..],
        ] {
            assert_eq!(standard_tag(tag), Some(Some(StandardTag::Int)));
        }
        assert_eq!(standard_tag(b"!local"), None);
        assert_eq!(standard_tag(b"!!timestamp"), Some(None));
    }

    #[test]
    fn quoting_preserves_string_type() {
        for profile in [Profile::Core, Profile::SerdeYaml] {
            for text in [
                "",
                "true",
                "null",
                "0b10",
                "010",
                "1e3",
                "1e9999",
                "340282366920938463463374607431768211456",
                ".nan",
                "hello",
                "a: b",
            ] {
                assert_eq!(
                    string_requires_quotes(text, profile),
                    !matches!(
                        resolve(text.as_bytes(), profile, false, None),
                        Ok(ScalarValue::Str(_))
                    )
                );
            }
        }
    }

    /// The first-byte dispatch must agree with checking every syntax.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn first_byte_dispatch_matches_full_scan() {
        fn full_scan(input: &[u8], profile: Profile) -> bool {
            null(input)
                || boolean(input).is_some()
                || integer_syntax(input, profile).is_some()
                || float_syntax(input)
        }

        // Every byte that can begin a null, boolean, integer or float, plus
        // a few that cannot.
        const WIDE: &[u8] = b"~nNtTfF0123456789+-.eExXoObBiInA_ ";
        // The same set without the rarer radix and float spellings, so the
        // exhaustive sweep can reach one more byte of length.
        const NARROW: &[u8] = b"~nNtTfF0123456789+-.eE";

        for profile in [Profile::Core, Profile::SerdeYaml] {
            for (alphabet, max_len) in [(WIDE, 3usize), (NARROW, 4usize)] {
                for len in 0..=max_len {
                    let total = alphabet.len().pow(len as u32);
                    for index in 0..total {
                        let mut code = index;
                        // A stack array keeps the sweep alloc-free, so the
                        // test compiles in the no-alloc tier. Max len is 4.
                        let mut bytes = [0u8; 4];
                        for slot in bytes[..len].iter_mut().rev() {
                            *slot = alphabet[code % alphabet.len()];
                            code /= alphabet.len();
                        }
                        let text = core::str::from_utf8(&bytes[..len]).unwrap();
                        assert_eq!(
                            string_requires_quotes(text, profile),
                            full_scan(&bytes[..len], profile),
                            "mismatch for {text:?} under {profile:?}"
                        );
                    }
                }
            }
        }
    }
}
