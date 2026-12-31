# codec

The adapter for import and export formats. It takes text and gives values, and never opens or runs anything.

- `src/import/` has a file for each format that Pirap reads. They share the helpers in `collect.rs` and `position.rs`.
- `src/export.rs` writes the formats that Pirap exports.
