# Pinned reference sources

These sources are vendored only for this development oracle. They are not part
of the `serde-ryml` package or its runtime dependency graph.

- `msyt/`: https://github.com/NiceneNerd/msyt at
  `d1acc2e84c8c79af508deb46075204576a46bbb2` (`msyt 1.4.0`).
- `msbt/`: https://github.com/NiceneNerd/msbt-rs at
  `9837597fe8e8349b6b079a0d17b9ac224df3984d`.

Oracle-only integration changes:

1. MSYT's `msbt` dependency is a path dependency on the adjacent pinned source.
2. MSYT's `serde_yaml` requirement is exactly `=0.9.34` (the upstream `0.9.17`
   requirement also resolves to that release unless locked elsewhere).
3. `msyt::botw` is public so the executable can name `Control`, `RawControl`, and
   related model types. All model fields, Serde attributes, base64 adapters, and
   binary behavior are unchanged.

No corpus data or generated MSBT/MSYT output is stored here.
