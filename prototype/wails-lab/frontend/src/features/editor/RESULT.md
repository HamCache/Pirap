# Script editor: Monaco 0.58.0 (phase 0 lab)

Open with `/?view=editor&theme=dark`. Measured on 2027-01-02 with Playwright WebKit and Chromium against `vite preview`, headless, on this Mac. Not measured in the Wails window.

## What works

- Typing `pm.res` lists `response`, `request` and `sendRequest`, typed from `core/libs/monaco/pm.d.ts.txt`. ArrowDown and Enter pick one.
- Typed Thai reaches the model unchanged. Composed Thai does too in Chromium (CDP `Input.imeSetComposition`). WebKit has no such call, so its test inserts the text as one input event: composition there is untested.
- Colours come from `theme.css`, in light and dark, and follow a change of the system scheme.
- Every request goes to the app's own host.

## Backspace on Thai

After `ที่`, one Backspace removes the tone mark, the next the vowel, the next the letter, in both browsers. Monaco does not remove the whole cluster.

## Size of the built files, in bytes

| File | Raw | gzip |
| --- | --- | --- |
| ScriptEditor.js | 3,422,000 | 874,000 |
| ts.worker.js | 3,974,000 | 1,075,000 |
| tsMode.js | 635,000 | 160,000 |
| editor.worker.js (not requested on open) | 341,000 | 99,000 |
| CSS and codicon.ttf | 345,000 | 104,000 |

## Memory of the whole app in the real window, display awake

| Editor view | Total |
| --- | --- |
| As Monaco comes | 415 to 445 MB |
| Without the types of the browser (`lib.dom` and friends) and the comments of the language types in the worker, and with every letter of the bundle in ASCII | about 340 MB |
| The same with `disableLayerHinting` and no overview ruler | 310 to 326 MB |
| Monaco without the TypeScript worker | 275 MB |

A focused text field alone adds about 47 MB in WebKit's GPU process, with or without Monaco. A sleeping display hides about 150 MB, so measure with the display awake.

## Time to ready

From navigation to the TypeScript worker answering, 5 fresh contexts each: Chromium 590 to 611 ms, WebKit 613 to 703 ms.

## Found on the way

- `getJavaScriptWorker()` rejects with `JavaScript not registered!` until Monaco's language mode has loaded, seen in both browsers with six pages at once. The client retries.
- `features/suggest/register.js` does not load the suggest list in 0.58.0. `suggestController.js` is imported directly.
