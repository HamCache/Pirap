---
name: js-packages
description: Open before you install, update or remove a JavaScript package, or write a command that runs one
type: decision
---
**Rule:** Every JavaScript package in this repository is installed and run with Bun, at the newest version that passes the npm audit (owner, 2027-01-02).
**Means:** It covers the app, the docs site, the tests and the tools, and the packages that come with another package. Use `bun add`, `bun install --frozen-lockfile`, `bun run` and `bunx`, never `npm`, `npx`, `yarn` or `pnpm`. Node may still run a tool that Bun starts. `bun audit` reads the same advisories as `npm audit`. Go modules are not covered: for those use `govulncheck`.
**Why:** The owner wants current packages without known vulnerabilities, and one package manager. On the day of the rule the docs site had ten, one of them critical, in a Vite that came with VitePress.
**How to apply:**
1. `./tasks/packages-check.sh` runs in CI. It fails on a lock file of another package manager and on any advisory.
2. Look for newer versions with `bun outdated`. It shows only the packages that `package.json` names.
3. When a package brings an old one with an advisory, put the newest version that works in `overrides`. Delete `node_modules`, build again and compare the output before you trust it.
4. When the newest version fails the audit or breaks the build, take the newest one that does not, and write it here.

**Held back**
- `vite` of `docs/` stays at 7. With Vite 8, VitePress 1.6.4 builds without an error but leaves out every `.lean.js` file, and the pages do not react to a click. Try again when VitePress 2 is stable.
