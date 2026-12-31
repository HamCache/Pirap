# e2e

The tests that cross packages, and the rules of the repository.

- `tests/layers.rs` fails when a package reaches past its layer.
- `tests/support/` holds what several tests share.
- `examples/perf/` measures the session for the performance gate. See [packages](../packages/README.md#performance).
