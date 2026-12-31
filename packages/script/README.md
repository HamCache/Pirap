# script

The engine that runs `pm` scripts, on QuickJS. It implements `ScriptRunner`: one call runs one script in a fresh context and blocks until it ends.

- `src/runner.rs` starts a thread for the engine and serves it from the thread of the caller: prints, sends and answers. When the script must end and the engine does not react, the caller leaves that thread behind.
- `src/engine.rs` runs the script, its timers and its promises, and keeps the limits. `src/memory.rs` counts every byte that QuickJS asks for.
- `src/native.rs` holds the only functions that JavaScript can call in Rust. Files, the network and other modules are not among them.
- `src/js/` is `pm` itself. `src/library.rs` joins the files into one module in the order of its list, compiles it once for each process and keeps the bytecode.
- `src/api.rs` lists every name for the autocomplete of the editor. `tests/api.rs` fails when the list and the engine differ.

## What the caller must do

- Hide secrets before it cuts a text. The engine cuts one printed text at 64 KiB, so that no script fills the memory.
- Resolve `{{variables}}` in a request that `ScriptHost::send` gets.
- Return from `ScriptHost::send` soon after its `StopSwitch` is pressed. A script ends only after its sends have ended.
- Read `outcome.changes` in order. A change without a value removes the variable.

## Lines

An error, a test and a printed text have their exact line. A script that is stopped inside a loop can name the statement before the loop, or no line, because QuickJS keeps no place for a jump.

## Add a name

Names that Pirap does not support yet are in the `forbid` lists of `src/js/pm.js`, `request.js`, `response.js`, `web.js` and `start.js`. Reading one ends the script with `NotSupported` and the line, also inside `try`. To support it, take it off the list, write it in `src/js/`, and add it to `src/api.rs`.

## Libraries

`libraries/` has each library as it was published, with its licence. `libraries.json` has the version, source and SHA-256, and `tasks/licences.py` reads it for the file of licences in the app. A script loads a library only when it uses it. `src/js/schema.js` spares `jsonSchema` the slow check of a schema that is plainly sound. `tests/schema.rs` compares it with ajv. `_` is lodash 3 and `require('lodash')` is lodash 4, the same as in Postman.

## Tests

- `tests/pm_api.rs` runs the scripts of `tests/pm_api/cases/` and compares them with `record.json`, which Newman made. After a change to a script, run `python3 tasks/pm_record.py <folder>`, where `<folder>` is one in which `npm install newman@6.2.3` ran.
- A difference on purpose is in `cases.json` with its reason.
- `tests/sandbox.rs` has the limits, the stop button, and scripts that try to break the engine.
- `cargo run --release -p pirap-script --example speed` measures one script. It fails when the p95 is over 20 ms.
