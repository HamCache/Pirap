---
name: restart-in-go
description: Open before you pick a tool, embed a web page in the app, or look for the old Rust code
type: decision
---
**Rule:** Pirap is written in Go with Wails v3, React and TypeScript (owner, 2027-01-02). It started again from phase 0 that day: the first commit of `main` holds only planning documents and the documentation site. Nothing of the app is built.
**Means:**
- The other tools are proposals until the owner picks them. Their one list is the table "Tools ที่เสนอ" in `.hamcache/history/pirap-api-client/plan.html#stack`. Change a name there, not in the phase pages, which speak of roles.
- Resource use is a gate, not a wish: phase 0 measures disk, build time and memory (gate T6) before anything else is built.
- A page that Pirap did not write, such as the output of `pm.visualizer`, never goes in an iframe of the main window. Wails says that any embedded iframe can reach the bound Go methods.
**Why:** The owner found that the Rust version used too much of the computer. On 2027-01-02 its build folder took 31 GB and its worktrees 129 GB.
**How to apply:** Measure before you claim that Go is lighter. A Wails app draws in WebKit processes, so count those too when you measure memory.
