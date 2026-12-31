# pirap

The app: `main.rs` wires the adapters to `application` and starts the window.

- `launch.rs` reads the arguments.
- `system.rs` holds the small ports of macOS, such as the clock, the clipboard and the editor.
- `dev.rs` shows a draft state, and `perf.rs` measures the window. Each needs the feature of its name.
