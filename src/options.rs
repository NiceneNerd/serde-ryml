//! Deserialization and serialization policies.

/// Scalar and compatibility semantics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// YAML 1.2 Core Schema with checked, non-coercing conversions.
    #[default]
    Core,
    /// Compatibility with `serde_yaml` 0.9.34.
    SerdeYaml,
}

/// Policy for repeated scalar mapping keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuplicateKeyPolicy {
    /// Pass every entry to the target Serde visitor.
    #[default]
    PassThrough,
    /// Reject a repeated key.
    Error,
    /// Keep the first occurrence and skip later values.
    FirstWins,
    /// Keep only the final occurrence.
    LastWins,
}

/// Policy for YAML aliases and merge keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferencePolicy {
    /// Expand references before deserialization.
    Resolve {
        /// Expand aliases.
        aliases: bool,
        /// Apply `<<` merge keys.
        merge: bool,
    },
    /// Reject aliases and merge keys.
    Reject,
}

impl Default for ReferencePolicy {
    fn default() -> Self {
        Self::Resolve {
            aliases: true,
            merge: true,
        }
    }
}

/// Policy for tags outside the YAML Core Schema.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnknownTagPolicy {
    /// Reject an unknown tag.
    #[default]
    Error,
    /// Deserialize the tagged value using its underlying representation.
    Ignore,
}

/// YAML representation used for serialized enum variants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnumOutput {
    /// Use an externally tagged singleton mapping.
    #[default]
    Map,
    /// Use a YAML local tag, such as `!Variant`.
    YamlTag,
}

/// Resource limits applied during reading and reference expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadLimits {
    /// Maximum source size in bytes.
    pub max_input_size: usize,
    /// Maximum container nesting depth.
    pub max_depth: usize,
    /// Maximum number of resolved nodes.
    pub max_nodes: usize,
    /// Maximum reference expansion multiplier. Zero disables this multiplier;
    /// `max_nodes` remains in force.
    pub max_expansion: u32,
}

impl Default for ReadLimits {
    fn default() -> Self {
        Self {
            max_input_size: 256 * 1024 * 1024,
            max_depth: 128,
            max_nodes: 16 * 1024 * 1024,
            max_expansion: 50,
        }
    }
}

/// Configuration for deserialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadOptions {
    /// Scalar compatibility semantics.
    pub profile: Profile,
    /// Repeated-key handling.
    pub duplicate_keys: DuplicateKeyPolicy,
    /// Alias and merge-key handling.
    pub references: ReferencePolicy,
    /// Unknown-tag handling.
    pub unknown_tags: UnknownTagPolicy,
    /// Resource limits.
    pub limits: ReadLimits,
}

impl ReadOptions {
    /// Options for a profile with that profile's default policies.
    pub const fn for_profile(profile: Profile) -> Self {
        match profile {
            Profile::Core => Self {
                profile,
                duplicate_keys: DuplicateKeyPolicy::PassThrough,
                references: ReferencePolicy::Resolve {
                    aliases: true,
                    merge: true,
                },
                unknown_tags: UnknownTagPolicy::Error,
                limits: ReadLimits {
                    max_input_size: 256 * 1024 * 1024,
                    max_depth: 128,
                    max_nodes: 16 * 1024 * 1024,
                    max_expansion: 50,
                },
            },
            Profile::SerdeYaml => Self {
                profile,
                duplicate_keys: DuplicateKeyPolicy::PassThrough,
                references: ReferencePolicy::Resolve {
                    aliases: true,
                    merge: false,
                },
                unknown_tags: UnknownTagPolicy::Ignore,
                limits: ReadLimits {
                    max_input_size: 256 * 1024 * 1024,
                    max_depth: 128,
                    max_nodes: 16 * 1024 * 1024,
                    max_expansion: 50,
                },
            },
        }
    }

    /// `serde_yaml` 0.9.34 compatibility options.
    pub const fn serde_yaml() -> Self {
        Self::for_profile(Profile::SerdeYaml)
    }
}

impl Default for ReadOptions {
    fn default() -> Self {
        Self::for_profile(Profile::Core)
    }
}

/// Configuration for serialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteOptions {
    /// String quoting semantics.
    pub profile: Profile,
    /// Enum representation.
    pub enums: EnumOutput,
    /// Maximum emitted container depth.
    pub max_depth: u32,
}

impl WriteOptions {
    /// Options for a profile with that profile's default enum representation.
    pub const fn for_profile(profile: Profile) -> Self {
        Self {
            profile,
            enums: match profile {
                Profile::Core => EnumOutput::Map,
                Profile::SerdeYaml => EnumOutput::YamlTag,
            },
            max_depth: 128,
        }
    }

    /// `serde_yaml` 0.9.34 compatibility options.
    pub const fn serde_yaml() -> Self {
        Self::for_profile(Profile::SerdeYaml)
    }
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self::for_profile(Profile::Core)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_defaults_are_strict_and_resolve_merges() {
        let read = ReadOptions::default();
        assert_eq!(read.profile, Profile::Core);
        assert_eq!(read.duplicate_keys, DuplicateKeyPolicy::PassThrough);
        assert_eq!(
            read.references,
            ReferencePolicy::Resolve {
                aliases: true,
                merge: true
            }
        );
        assert_eq!(read.unknown_tags, UnknownTagPolicy::Error);
        assert_eq!(WriteOptions::default().enums, EnumOutput::Map);
    }

    #[test]
    fn legacy_profile_disables_merges_and_enables_yaml_tags() {
        let read = ReadOptions::serde_yaml();
        assert_eq!(read.profile, Profile::SerdeYaml);
        assert_eq!(
            read.references,
            ReferencePolicy::Resolve {
                aliases: true,
                merge: false
            }
        );
        assert_eq!(read.unknown_tags, UnknownTagPolicy::Ignore);
        assert_eq!(WriteOptions::serde_yaml().enums, EnumOutput::YamlTag);
    }
}
