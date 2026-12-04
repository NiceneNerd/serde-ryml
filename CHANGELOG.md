# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Added alloc-gated `Value` and `BorrowedValue` dynamic YAML values, including
  `to_value`, `from_value`, ordered mappings, indexing, and conversions between
  borrowed and owned values. Local tags round-trip on scalars, sequences,
  mappings, and scalar mapping keys. Borrowed scalar text and tags borrow from
  caller-owned trees through `from_tree` and `from_fixed_tree`.

### Changed

- Plain scalars are now emitted unquoted whenever YAML allows them to be
  plain, matching the presentation of `serde_yaml` 0.9. A leading `-`, `?` or
  `:` is an indicator only when it stands alone or is followed by whitespace,
  so values such as `a#`, `-foo`, `?foo` and `:foo` are no longer quoted.
  Scalars that contain `,`, `[`, `]`, `{` or `}` keep the emitter's own style
  choice, so trees emitted in flow style stay valid.

### Performance

- Serialization writes plain scalars with an explicit style instead of leaving
  the choice to the emitter, which removes a second scan of every plain
  scalar. Combined with a first-byte dispatch for the schema checks that
  decide whether a string must be quoted, this is roughly 7-14% faster on the
  neutral write workloads (see `benches/results/2026-12-02-E5-1620v3.md`).
