# e2e

The tests that cross packages, and the rules of the repository.

- `tests/layers.rs` fails when a package reaches past its layer.
- `tests/folders.rs` fails on a file in the wrong place, an old folder name, and a package without a README or a row in the table of packages.
- `tests/support/` holds what several tests share.
- `examples/perf/` measures the session for the performance gate. See [packages](../packages/README.md#performance).
