---
name: wails-facts
description: Open before you build, package, test or measure the app, show HTML that Pirap did not write, run a script, or write the editor, the canvas or the AI panel
type: reference
---
**Rule:** Phase 0 measured these on 2027-01-02 with Wails 3.2.0. The code is in `prototype/wails-lab`, a throwaway lab. Its numbers and the proof are in `.hamcache/history/pirap-api-client/phases/00-glass-lab.html`.
**Means:** Facts about the tools, seen on macOS 27 and on the CI runners of Windows and Ubuntu 24.04. They are not choices of the owner, and a later version of a tool can change them.

**Window and build**
- macOS: build with `-tags production,private_mac_apis`. Without the second tag WebKit paints an opaque page and no desktop shows through the glass.
- `app.Quit()` on macOS ends the process, so `app.Run()` never returns. Set an exit code in `PostShutdown`.
- Ubuntu 24.04: the `.deb` has to install an AppArmor profile with `userns`, or WebKit crashes at start. An AppImage cannot do that and does not open there.
- `wails3 generate appimage` downloads a tool whose version is not pinned. Pin it and check its SHA-256 before the first release.

**Scripts of the user**
- Sobek runs in a separate process. The parent stops it on time and reads its memory every 5 ms. `regexp2.DefaultMatchTimeout` is needed too.
- Sobek has no `Intl`, `URL`, `TextEncoder`, `structuredClone`, `atob` or `async function*`.

**HTML that Pirap did not write**
- Only a webview of our own, laid over the Wails window, holds. A second Wails window does not. It needs macOS 13.3.
- The guarded view of Windows and Linux does not exist yet.

**Screens**
- Monaco: import `suggestController.js` by itself. `getJavaScriptWorker()` rejects until the language is loaded, so try again. The view takes about 316 MB.
- React Flow: set `nodeDragThreshold={0}` and keep its attribution.
- AI: use Wails `stream.go`, not events. Give the AI SDK a model object, never a string. Go removes the key from the answer, its headers and its errors, also when two pieces share it.
- In a build script, turn an absolute path into a URL with `pathToFileURL` before `import()`. On Windows `import("D:\...")` fails.

**Measuring**
- A sleeping display hides about 150 MB. Measure with `caffeinate -d -u`.
- While the screen is locked, WebKit draws nothing in a window, and a bench reports that it got no answer. Browser tests without a window still work.
- A focused text field alone adds about 47 MB in the GPU process of WebKit.
- A check must fail on a broken page. Wait for an element of the view, and never for the process only: the first bench of the lab passed an editor that did not open.
**Why:** Each one cost hours to find, and none is in the documentation of Wails.
**How to apply:** Copy the design from the lab, not the code. When a new version of Wails or WebKit changes one of these, correct it here.
