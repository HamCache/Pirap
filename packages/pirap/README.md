# pirap

The app: `main.rs` wires the adapters to `application` and starts the window.

- `launch.rs` reads the arguments.
- `system.rs` holds the small ports of macOS, such as the clock, the clipboard, random bytes, the browser and the editor.
- `sending.rs` puts the parts of a send together: the client, the script engine, the listener for a login and its words.
- `pages.rs` opens the page of a script in the locked web view.
- `dev.rs` shows a draft state, and `perf.rs` measures the window. Each needs the feature of its name.
