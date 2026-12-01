# Compatibility contract

`serde-ryml` has two scalar profiles:

- **Core** (the default): YAML 1.2 Core Schema, checked conversions, no
  cross-type string coercion, aliases and merge keys resolved with budgets.
- **SerdeYaml**: semantic compatibility with `serde_yaml` 0.9.34, including
  type-guided scalar handling, tagged enums, aliases without automatic merge
  keys, duplicate pass-through, and legacy native-byte behavior.

## Oracle pins

| Component | Version or commit |
|---|---|
| `ryml` | 0.4.0 |
| `serde_yaml` | 0.9.34 |
| `yaml_serde` | 0.10.x |

## Deliberate data-model limits

The crate is tree-backed and supports scalar mapping keys only. Composite
sequence/mapping keys produce `Unsupported::ContainerKey`. It does not preserve
comments, presentation details, anchor identity, or alias object identity
through arbitrary Rust values. It has no built-in dynamic `Value`, event backend,
async adapter, or direct-to-emitter serializer.
