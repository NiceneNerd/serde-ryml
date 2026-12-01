//! Structured errors shared by every feature tier.

use core::fmt;

use ryml::{CapacityError, NodeId, Span};

use crate::binary::Base64Error;
use crate::schema::ScalarError;

/// The broad category of an expected YAML representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expected {
    /// A scalar value.
    Scalar,
    /// A sequence.
    Sequence,
    /// A mapping.
    Mapping,
    /// A scalar mapping key.
    ScalarKey,
    /// A null scalar.
    Null,
    /// A boolean scalar.
    Bool,
    /// An integer scalar.
    Integer,
    /// A floating-point scalar.
    Float,
    /// A string scalar.
    String,
    /// A byte scalar or sequence.
    Bytes,
    /// An enum or enum variant.
    Enum,
}

impl fmt::Display for Expected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Scalar => "a scalar",
            Self::Sequence => "a sequence",
            Self::Mapping => "a mapping",
            Self::ScalarKey => "a scalar mapping key",
            Self::Null => "null",
            Self::Bool => "a boolean",
            Self::Integer => "an integer",
            Self::Float => "a floating-point number",
            Self::String => "a string",
            Self::Bytes => "bytes",
            Self::Enum => "an enum",
        })
    }
}

/// Constructs deliberately unsupported by this format crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// A sequence or mapping used as a mapping key.
    ContainerKey,
    /// A multiline scalar used as a mapping key.
    MultilineKey,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ContainerKey => "composite mapping keys are unsupported",
            Self::MultilineKey => "multiline mapping keys are unsupported",
        })
    }
}

/// The specific failure, independent of optional source-location context.
#[derive(Debug)]
#[non_exhaustive]
pub enum ErrorKind {
    /// No YAML document was present.
    NoDocument,
    /// A single-document API received multiple documents.
    MultipleDocuments,
    /// The input exceeds its configured byte limit.
    InputLimitExceeded {
        /// Configured limit.
        limit: usize,
    },
    /// Container nesting exceeds its configured limit.
    DepthLimitExceeded {
        /// Configured limit.
        limit: usize,
    },
    /// Resolved input exceeds its configured node limit.
    NodeLimitExceeded {
        /// Configured limit.
        limit: usize,
    },
    /// Reference expansion exceeds its configured multiplier.
    ExpansionLimitExceeded,
    /// The YAML syntax is invalid.
    Parse(ryml::parse::ParseError),
    /// YAML emission failed.
    Emit(ryml::EmitError),
    /// An input or output stream failed.
    #[cfg(feature = "std")]
    Io(std::io::Error),
    /// Caller-provided or allocator-provided capacity was exhausted.
    Capacity(CapacityError),
    /// A node or scalar span is invalid for its backing buffers.
    InvalidSpan,
    /// Scalar filtering was disabled when the tree was parsed.
    UnfilteredScalar,
    /// The node has the wrong YAML representation.
    Expected(Expected),
    /// A scalar could not be converted to its requested type.
    Scalar(ScalarError),
    /// Decoded scalar text is not valid UTF-8.
    InvalidUtf8,
    /// A mapping contains a repeated key rejected by policy.
    DuplicateKey,
    /// An alias or merge key was rejected by policy.
    Reference(ryml::ResolveError),
    /// An unknown tag was rejected by policy.
    UnknownTag,
    /// A base64 scalar is malformed.
    Base64(Base64Error),
    /// The data model construct is outside the crate's supported subset.
    Unsupported(Unsupported),
    /// A custom error produced by a Serde visitor or serializer.
    Custom {
        /// Formatted message where allocation is available.
        #[cfg(feature = "alloc")]
        message: alloc::string::String,
    },
}

/// An error with optional tree-node context.
#[derive(Debug)]
pub struct Error {
    kind: ErrorKind,
    node: Option<NodeId>,
    span: Option<Span>,
}

impl Error {
    /// Construct an error without node context.
    pub const fn new(kind: ErrorKind) -> Self {
        Self {
            kind,
            node: None,
            span: None,
        }
    }

    /// Attach a tree node to an error.
    pub const fn at(mut self, node: NodeId) -> Self {
        self.node = Some(node);
        self
    }

    /// Attach the scalar span to an error.
    pub const fn with_span(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    /// The failure category.
    pub const fn kind(&self) -> &ErrorKind {
        &self.kind
    }

    /// The node at which the failure was detected, when known.
    pub const fn node(&self) -> Option<NodeId> {
        self.node
    }

    /// The scalar span associated with the failure, when known.
    pub const fn span(&self) -> Option<Span> {
        self.span
    }

    pub(crate) fn expected(expected: Expected, node: NodeId) -> Self {
        Self::new(ErrorKind::Expected(expected)).at(node)
    }

    pub(crate) fn scalar(error: ScalarError, node: NodeId) -> Self {
        let kind = if error == ScalarError::InvalidUtf8 {
            ErrorKind::InvalidUtf8
        } else {
            ErrorKind::Scalar(error)
        };
        Self::new(kind).at(node)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ErrorKind::NoDocument => f.write_str("no YAML document found")?,
            ErrorKind::MultipleDocuments => f.write_str("expected exactly one YAML document")?,
            ErrorKind::InputLimitExceeded { limit } => {
                write!(f, "input exceeds the configured {limit}-byte limit")?
            }
            ErrorKind::DepthLimitExceeded { limit } => {
                write!(f, "YAML nesting exceeds the configured depth of {limit}")?
            }
            ErrorKind::NodeLimitExceeded { limit } => write!(
                f,
                "resolved YAML exceeds the configured limit of {limit} nodes"
            )?,
            ErrorKind::ExpansionLimitExceeded => {
                f.write_str("reference expansion limit exceeded")?
            }
            ErrorKind::Parse(error) => error.fmt(f)?,
            ErrorKind::Emit(error) => error.fmt(f)?,
            #[cfg(feature = "std")]
            ErrorKind::Io(error) => error.fmt(f)?,
            ErrorKind::Capacity(error) => error.fmt(f)?,
            ErrorKind::InvalidSpan => f.write_str("invalid or unresolvable YAML scalar span")?,
            ErrorKind::UnfilteredScalar => {
                f.write_str("unfiltered YAML scalars are unsupported")?
            }
            ErrorKind::Expected(expected) => write!(f, "expected {expected}")?,
            ErrorKind::Scalar(error) => write!(f, "invalid YAML scalar: {error:?}")?,
            ErrorKind::InvalidUtf8 => f.write_str("decoded YAML scalar is not valid UTF-8")?,
            ErrorKind::DuplicateKey => f.write_str("duplicate YAML mapping key")?,
            ErrorKind::Reference(error) => error.fmt(f)?,
            ErrorKind::UnknownTag => f.write_str("unknown YAML tag")?,
            ErrorKind::Base64(error) => error.fmt(f)?,
            ErrorKind::Unsupported(error) => error.fmt(f)?,
            ErrorKind::Custom {
                #[cfg(feature = "alloc")]
                message,
            } => {
                #[cfg(feature = "alloc")]
                f.write_str(message)?;
                #[cfg(not(feature = "alloc"))]
                f.write_str("custom Serde error")?;
            }
        }
        if let Some(node) = self.node {
            write!(f, " at node {}", node.get())?;
        }
        if let Some(span) = self.span {
            write!(f, " (byte span {}+{})", span.start(), span.len())?;
        }
        Ok(())
    }
}

impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match &self.kind {
            ErrorKind::Parse(error) => Some(error),
            ErrorKind::Emit(error) => Some(error),
            #[cfg(feature = "std")]
            ErrorKind::Io(error) => Some(error),
            ErrorKind::Capacity(error) => Some(error),
            ErrorKind::Reference(error) => Some(error),
            ErrorKind::Base64(error) => Some(error),
            _ => None,
        }
    }
}

impl serde::de::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        #[cfg(feature = "alloc")]
        {
            Self::new(ErrorKind::Custom {
                message: alloc::format!("{msg}"),
            })
        }
        #[cfg(not(feature = "alloc"))]
        {
            let _ = msg;
            Self::new(ErrorKind::Custom {})
        }
    }
}

impl serde::ser::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        <Self as serde::de::Error>::custom(msg)
    }
}

impl From<ryml::parse::ParseError> for Error {
    fn from(error: ryml::parse::ParseError) -> Self {
        Self::new(ErrorKind::Parse(error))
    }
}

impl From<ryml::EmitError> for Error {
    fn from(error: ryml::EmitError) -> Self {
        Self::new(ErrorKind::Emit(error))
    }
}

#[cfg(feature = "std")]
impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::new(ErrorKind::Io(error))
    }
}

impl From<CapacityError> for Error {
    fn from(error: CapacityError) -> Self {
        Self::new(ErrorKind::Capacity(error))
    }
}

impl From<ryml::ResolveError> for Error {
    fn from(error: ryml::ResolveError) -> Self {
        Self::new(ErrorKind::Reference(error))
    }
}

impl From<Base64Error> for Error {
    fn from(error: Base64Error) -> Self {
        Self::new(ErrorKind::Base64(error))
    }
}
