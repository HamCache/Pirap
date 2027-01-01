# script

The engine that runs `pm` scripts, on QuickJS. It implements `ScriptRunner`: one call runs one script in a fresh context and blocks until it ends.

- `src/runner.rs` starts a thread for the engine and serves it from the thread of the caller: prints, sends and answers. When the script must end and the engine does not react, the caller leaves that thread behind and counts it until it ends.
- `src/engine.rs` runs the script, its timers and its promises, and keeps the limits. `src/memory.rs` counts every byte that QuickJS asks for, and what the script holds outside of it: answers, tests, changes and printed lines.
- `src/answers.rs` keeps the answers of `pm.sendRequest` as long as the script can reach them.
- `src/native.rs` holds the only functions that JavaScript can call in Rust. Files and the network are not among them: a request and a package come from `ScriptHost`.
- `src/packages.rs` finds the file that a package asks for among the files that the host gave, and is the only loader of modules in the engine. `src/js/require.js` runs CommonJS and keeps what ran.
- `src/js/` is `pm` itself. `src/library.rs` joins the files into one module in the order of its list, compiles it once for each process and keeps the bytecode.
- `ports/pm.rs` of `pirap-application` lists every name for the autocomplete of the editor, with the key of its words in `packages/text`. `tests/api.rs` fails when the list and the engine differ, and `tests/completion.rs` when a name has no words or words have no name.

## What the caller must do

- Give a `SecretHider` with `ScriptHost::secrets`. The engine hides the secrets in a printed text, a reason and an error first and cuts the text at 64 KiB after that, so no part of a secret is left at the cut. A name of a test and a value of a change arrive as the script wrote them.
- Resolve `{{variables}}` in a request that `ScriptHost::send` gets.
- Ask the user, check the checksum and unpack before `ScriptHost::package` answers. The engine runs every file that it gets. A refusal ends the script, also inside `try`.
- Return from `ScriptHost::send` and `ScriptHost::package` soon after the `StopSwitch` is pressed. A script ends only after its sends have ended.
- Read `outcome.changes` in order. A change without a value removes the variable.

## Limits

`ScriptLimits` has the time, the memory and the size of one answer. The memory counts JavaScript and everything the engine holds for the script. These are fixed:

| What | Most | Then |
| --- | --- | --- |
| Tests | 10,000 | the script ends with an error |
| Printed lines | 10,000 lines or 16 MiB | one warning, the rest is left out |
| One printed text or reason | 64 KiB | it is cut |
| A page of `pm.visualizer` with its data | 10 MiB | the outcome has a problem with its line, the script goes on |
| Threads left behind | 4 | a new script does not start and says why |

QuickJS cannot be interrupted inside some of its own loops, such as `[].concat({ length: 2 ** 53 - 1, [Symbol.isConcatSpreadable]: true })`. The caller gets `RanTooLong` in time, but the thread of that script uses one core until Pirap quits. `src/js/base.js` checks the length in the methods of `Array.prototype` before the source of the user is read, which stops the common ones.

## Lines

An error, a test and a printed text have their exact line. A script that is stopped inside a loop can name the statement before the loop, or no line, because QuickJS keeps no place for a jump.

## Pages

`pm.visualizer.set` hides secrets in the template and the data, draws with Handlebars, then hides them again in the page, because Handlebars writes `=` and `&` in another way. A template that cannot be drawn is a problem in the outcome, not an error of the script.

## Add a name

Names that Pirap does not support yet are in the `forbid` lists of `src/js/pm.js`, `request.js`, `response.js`, `web.js` and `start.js`. Reading one ends the script with `NotSupported` and the line, also inside `try`. To support it, take it off the list, write it in `src/js/`, and add it to `ports/pm.rs` of `pirap-application`, with words in the `pm` section of `packages/text/languages/`.

## Packages

`pm.require('npm:name@1.2.3')` and `pm.require('jsr:@scope/name@1.2.3')` run a package in the context of the script, so it has the same limits and the same names, `pm` included. CommonJS, ES modules and JSON can use each other, with `exports`, `imports`, `main` and `type` of `package.json`. These end with an error that says why:

- a part of Node.js, such as `fs` or `http`, and a module that is not among the dependencies of the package
- `import()`, in a package and in a script
- an ES module that still waits for a promise at its top level
- an ES module that is required while another one is still loading

`require.resolve`, `import.meta.url`, `Buffer` and a map of files in `browser` are not there. An error in the syntax names the file and the line, never the code.

## Libraries

`libraries/` has each library as it was published, with its licence. `libraries.json` has the version, source and SHA-256, and `tasks/licences.py` reads it for the file of licences in the app. A script loads a library only when it uses it. `src/js/schema.js` spares `jsonSchema` the slow check of a schema that is plainly sound. `tests/schema.rs` compares it with ajv. `_` is lodash 3 and `require('lodash')` is lodash 4, the same as in Postman.

## Dates, numbers and the order of words

QuickJS has no `Intl`. `src/js/intl.js` has `DateTimeFormat`, `NumberFormat`, `Collator`, `localeCompare` and every `toLocale…String` for `en-US`, `en`, `en-CA` and `en-GB`, with each time zone that the computer knows. No locale means `en-US`. Everything else ends the script with `NotSupported` and the line, never with a wrong text:

- another locale, calendar, digits or rounding
- `timeZoneName`, `era`, `dayPeriod`, a `timeStyle` of `long` or `full`, `h11` and `h24`, a year before 1
- a rare set of parts, such as an hour without its minute but with seconds, or a weekday beside a year alone
- `unit`, compact and scientific notation, `narrowSymbol` and the name of a currency
- `localeCompare` with a letter outside Latin
- `formatRange`, `PluralRules`, `RelativeTimeFormat`, `ListFormat`, `DisplayNames`, `Segmenter`, `Locale`, `DurationFormat`, `getCanonicalLocales` and `supportedValuesOf`

## What differs from Newman

`tests/pm_api/cases.json` has the reason and the result of each difference that a case shows. In short:

- `await` works outside a function, `pm.sendRequest` gives a promise, and an async test is waited for.
- A failed send gives an error and no response.
- A test that throws `null` or `undefined` fails. The sandbox of Postman also marks it as not passed, but the report of Newman counts only tests with an error.
- A reason has whole values. Newman cuts a value at about 40 letters.
- `responseCode.detail` and `details().detail` have words of Pirap for each code.
- The words of an error of the language come from QuickJS.
- `{{name}}` of a variable that holds an object or a list becomes its JSON. Newman writes `[object Object]`.
- `Intl` is there. The sandbox of Newman has only the `toLocale…String` methods.
- `Buffer` is not there. `typeof Buffer` is `'undefined'`, and a script that uses it ends with `NotSupported`.
- A value that is no text, such as a number or a list, keeps its type: a change says if the value is text or JSON, and the caller gives it back that way. `undefined`, `NaN` and a function become `null` and a date becomes text, the same as in Newman. A `BigInt`, on which Newman breaks, becomes text.

## Tests

- `tests/pm_api.rs` runs the scripts of `tests/pm_api/cases/` and compares them with `record.json`, which Newman made. After a change to a script, run `python3 tasks/pm_record.py <folder>`, where `<folder>` is one in which `npm install newman@6.2.3` ran.
- `// next script` in a case starts the second script of the same send: the first belongs to the collection, the second to the request.
- A difference on purpose is in `cases.json` with its reason.
- `tests/packages.rs` runs packages that the test writes. `e2e/tests/script_packages.rs` downloads them from a registry on this computer.
- `tests/limits.rs` has what a script may keep, print and send. `tests/sandbox.rs` has the limits of time and memory, the stop button, and scripts that try to break the engine.
- `cargo run --release -p pirap-script --example speed` measures one script. It fails when the p95 is over 20 ms.
