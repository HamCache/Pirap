# Sobek or QuickJS for `pm` scripts

Take Sobek in a separate process: it starts in 3 ms with 11 MB, and the parent stopped every script we tried, in time and below 512 MB.

Measured on 2027-01-02 on an Apple M5 with macOS 27.3.1 and Go 1.27.5. The time limit was 500 ms for loops and regular expressions and 10 s for memory. The parent waits 300 ms more before it kills. The memory cap was 256 MB.

| | Sobek `32fe722227d3` | QuickJS, `qjs` v0.2.4 on wazero v1.9.0 |
| --- | --- | --- |
| Endless loop, time after the limit | 2 ms | 3 to 4 ms |
| Regular expression, time after the limit | 105 to 110 ms | 3 to 6 ms |
| Engine's interrupt enough for loop and regex | Loop yes. Regex only with `regexp2.DefaultMatchTimeout` set, otherwise the parent kills | Yes |
| Loop inside a built-in (`indexOf` on a huge length) | No, the parent kills 302 ms after the limit | Yes, 4 to 181 ms |
| Who stops a script that fills memory | The parent | The parent |
| Highest peak RSS with the 256 MB cap | 269 MB | 306 MB |
| Peak RSS of an empty script | 11 MB | 77 MB, 30 MB with a compile cache |
| Start of the child, median of 10 | 3 ms | 273 to 342 ms, 73 to 95 ms with a compile cache |
| Added to a stripped 2.7 MB binary | 8.3 MB | 4.4 MB |
| Licence | MIT | MIT, wazero is Apache-2.0 |

"Time after the limit" runs until the process is gone. Start times come from the test binary, which holds both engines.

## Language features

Both engines run `pm.test` (pass, fail and async), `pm.environment`, `require` of source text, async/await with `setTimeout`, tagged templates, optional chaining, private fields, BigInt, `for await`, lookbehind, Unicode properties, `Object.groupBy` and `toSorted`.

| Missing or wrong | Sobek | QuickJS |
| --- | --- | --- |
| `async function*` | Syntax error | Works |
| `Intl` | Missing | Missing |
| `Number.toLocaleString("en-US")` | Throws a RangeError, it reads the locale as a radix | Returns no separators |
| `Date.toLocaleString` with a locale and `timeZone` | Ignores both | Ignores the locale, always UTC |
| Local time zone | Works | Always UTC |
| `structuredClone`, `URL`, `TextEncoder` | Missing | Missing |
| `atob` | Missing | Works |

## Memory

- Without the parent's cap, one Sobek script reached 5,957 MB in 10 s. Sobek has no limit of its own.
- The limit of QuickJS counts only its own heap. Growing the WebAssembly memory copies it, so a 64 MB limit peaked at 323 MB and a 128 MB limit at 524 MB.
- The parent reads the child's memory every 5 ms and kills at 256 MB. On macOS it takes the larger of RSS and footprint, because macOS compresses memory.

## What phase 2 has to build

1. A script process: the app starts itself again before it creates the Wails app, with an empty environment, one script on stdin and JSON on stdout.
2. Three stops: Sobek's interrupt with the `regexp2` match timeout, the parent's kill after a grace period, and a timer in the child for when the app is gone.
3. The memory sampler in one adapter per system. Linux reads `/proc`. Windows uses a Job Object, which also holds a hard limit of twice the cap.
4. Runs of `TestLimits` on Linux and Windows in CI. Here both only compile, and nobody has run them.
5. A replacement for `toLocaleString`, and `Intl`, `URL`, `atob`, `TextEncoder` and `structuredClone` written in Go or JavaScript. A clear error for `async function*`.
6. The real `pm` API and the real library modules. This prototype has a small `pm` and tried no large library such as `crypto-js`.
