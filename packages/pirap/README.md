# pirap

The app: `main.rs` wires the adapters to `application` and starts the window.

- `launch.rs` reads the arguments.
- `system.rs` holds the small ports of macOS, such as the clock, the clipboard, random bytes, the browser and the editor.
- `sending.rs` puts the parts of a send together: the client, the script engine, the listener for a login and its words.
- `pages.rs` opens the page of a script in the locked web view.
- `svg.rs` draws an SVG answer in a process of its own: the app starts itself again as `pirap --draw-svg`, writes the SVG to it and reads the size and the PNG. That process ends itself after 10 seconds or over 1 GB, and the app ends it after 12 seconds.
- `dev.rs` shows a draft state, and `perf.rs` measures the window. Each needs the feature of its name.
- `pirap --perf <workspace> <requests>` measures in two runs: the lists of the first folder, then the tree, 50 tabs, typing and an answer of 10 MB in the second one. The answer comes from a server in the process, on 127.0.0.1. Without the second folder those rows are not measured.
