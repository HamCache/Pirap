# AI SDK in the window, key in Go

It works on macOS. Measured on 2027-01-02 on macOS 27.3.1 (arm64), Wails 3.2.0, `ai` 7.1.23 and `@ai-sdk/anthropic` 4.0.129, in a real window against a mock server on the same computer. Run `./probe.sh stream`. Windows and Linux were not run.

| Check | Result |
|---|---|
| 1. Pieces | First piece on the page 1 to 3 ms after it left the server (limit 200 ms). All 200 in order. Gap p50 20 ms, p95 21 to 23 ms, longest 38 ms. Spread over 3,986 ms; the server took 3,981 ms |
| 2. Stop | The server saw the cancel 2 ms after the press (limit 1 s). The page kept the 100 pieces it had |
| 3. Tool | The tool ran in the window. The second request carried the window's real size, 1024 by 640 |
| 4. Key | The server got the key in all 4 requests. It was in none of: DOM, 6,725 strings of reachable state, 325 events, their decoded bytes, 6 call responses |
| 5. Headers | The page set `authorization` and `x-api-key` on 4 requests. 0 reached the server |

Each window check was seen to fail when its code was broken. State inside closures cannot be searched, but the window gets data from Go only through the events and call responses, and all of those were searched.

## Events or stream.go

Use `stream.go` in phase 8. Events pass every check here, but streams fit better on all three systems:

- A throwaway window with the same 200 pieces measured first piece 1 ms, delay p95 1 ms, gap p50 20 ms and p95 21 ms. Closing it in the page reached Go in 1 ms.
- It sends raw bytes. Events need base64, a third larger, and each one is run as a script in the page. Wails moves events over 8 KB to a second request because WebKit keeps their memory.
- It goes only to the page that opened it, and a reload or a closed window cancels the request by itself. Our events code does not do that.
- On Windows each poll is a complete response, so it avoids the limit that stops a normal streamed answer. This comes from reading the source, not from a run.

Events also brought a real bug: with a full event queue, the app hung on quit, because Wails stops services on the main thread that the queue waits for. `ServiceShutdown` now waits at most 1 second. The hang was reproduced before the fix and not after it.

## Size

The SDK adds 152.8 KB gzip in three lazy chunks: 64.9 core, 43.6 Anthropic, 44.3 shared code with zod. A fourth chunk of 3.5 KB is for the Vercel gateway and is not used. The page with the Wails runtime is 10.1 KB. The first load grows by 0.3 KB. Import `ai` with direct destructuring: through `Promise.all` it was about 225 KB.

## Risk left

- Windows and Linux: speed of events in WebView2 and WebKitGTK, and streams on both. CI has to run `probe.sh stream` there.
- Real providers: TLS, proxies, slow networks and error bodies were not tested. Go removes the key from the body, the passed headers and the error, also when two pieces share it, and holds back only bytes that may start the key.
- The SDK calls the Vercel gateway from the window when a model is given as a plain string. Always pass a model object, and block outside addresses with a CSP.

## Phase 8 has to build

- The same `fetch` over `stream.go`, with generated bindings in place of method names as text.
- Keys from the credential store, and saved addresses and key headers for each provider.
- An allow-list of API paths for each provider, a time limit for a silent server, and limits on the size of an answer and on requests at the same time.
- Real tools, with the user's approval where they change something. The lab's own `main.go` does not register the service, so Send works only in `probe.sh stream`.
