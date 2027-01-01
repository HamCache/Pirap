# webview

Shows the page that a script made with `pm.visualizer.set`, in a WebKit view that reaches no file, no variable and no host by itself. This package is the only place that talks to WebKit, and it holds the `unsafe` code for it.

- `src/lib.rs` has what the caller gives (`LockedPage`), what it hears (`PageEvent`) and why a page is not shown (`WhyClosed`).
- `src/locks.rs` has the rule list, the WebKit features that are turned off and the scripts that run before the page.
- `src/view.rs` opens the view and keeps its delegate and its menu. When the process of the page ends, the delegate tells `WhyClosed::ProcessEnded`, and the caller takes the empty view away.
- `src/testing.rs`, behind the feature `testing`, runs a view that nobody sees. Its window is never ordered in, and the process may not become active.

## The locks

The page comes from a server and a script, so it is not trusted. Each lock stays when another one fails:

| Lock | Stops |
| --- | --- |
| The content policy of `PageAccess::document` in `application` | Requests of the page, before the host is allowed |
| The rule list, which blocks every address but the allowed hosts | The same requests, and DNS lookups of `dns-prefetch`, which the policy lets through |
| The navigation delegate | Links, forms, `location` and a refresh, also in a frame |
| `LinkPreconnect` and `PeerConnectionEnabled` off, `RTCPeerConnection` removed | Preconnects and peer connections, which the policy does not stop |
| The menu keeps Copy, and there is no link preview and no drop | Ways out that the user could press by mistake |

The two features are private switches of WebKit. When one is missing or stays on, `PageView::open` returns `WhyClosed::NoSwitch`, and the page must not be shown another way.

## Test

`cargo test -p pirap-e2e --test visualizer` is gate T9. It first opens the same page without locks: when a way out does not reach the local server there, the test fails, because its silence in the locked page would prove nothing. The gate also kills the process of a page and waits to hear that the page is closed. WebKit loads media only for a view in a window, so both views get one that is never shown.
