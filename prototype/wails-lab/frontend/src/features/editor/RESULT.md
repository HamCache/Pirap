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

| File | Raw | gzip -9 |
| --- | --- | --- |
| ScriptEditor.js | 3,421,166 | 861,332 |
| ScriptEditor.css | 164,804 | 23,623 |
| tsMode.js | 635,064 | 159,645 |
| tsMode.css | 25,946 | 4,931 |
| javascript.js | 5,268 | 2,041 |
| ts.worker.js | 6,956,795 | 1,485,594 |
| editor.worker.js (not requested on open) | 340,981 | 98,556 |
| codicon.ttf | 154,520 | 75,832 |

## Time to ready

From navigation to the TypeScript worker answering, 5 fresh contexts each: Chromium 590 to 611 ms, WebKit 613 to 703 ms.

## Found on the way

- `getJavaScriptWorker()` rejects with `JavaScript not registered!` until Monaco's language mode has loaded, seen in both browsers with six pages at once. The client retries.
- `features/suggest/register.js` does not load the suggest list in 0.58.0. `suggestController.js` is imported directly.
