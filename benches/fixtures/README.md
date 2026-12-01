# Benchmark fixtures

Files in this directory are development-only benchmark inputs; the published
`serde-ryml` package excludes `benches/`.

## Neutral workloads

| File | Source |
|---|---|
| `workflow.yml` | This repository's CI workflow, copied for a real map/list/script workload. |
| `openapi-petstore.yaml` | [OAI/OpenAPI-Specification](https://github.com/OAI/OpenAPI-Specification), `_archive_/schemas/v3.0/pass/petstore.yaml`, Apache-2.0. |

The typed configuration, record collection, text documents, and stream are
generated deterministically in `benches/models.rs`. They use only scalar and
container semantics shared by every backend.

## Application workloads

These are real, tag-rich Nintendo-format YAML files. The MSYT files use the
pinned MSYT 1.4.0 model; the BYML and AAMP files are output produced by roead's
YAML features.

| File | Original source |
|---|---|
| `application/ArmorHead.msyt` | MSYT 1.4.0 text document (`ActorType/ArmorHead.msyt`). |
| `application/Gerudo_Ch_FindingValetta.msyt` | MSYT 1.4.0 document with controls, literal blocks, and trailing whitespace. |
| `application/LevelSensor.yml` | roead BYML output. |
| `application/MainFieldLocation.yml` | roead BYML output. |
| `application/aamp-test.yml` | roead AAMP output. |

AAMP is deserialization-only in the benchmark: its tags identify AAMP types, and
a neutral benchmark model deliberately does not reconstruct them on output.
