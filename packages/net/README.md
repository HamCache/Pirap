# net

The adapter that sends requests. `Http` implements the `Sender` port of `application`.

- An order comes with every variable filled in. `net` signs it, sends it, follows redirects and answers a challenge, because a signature depends on the final target.
- `src/run.rs` is one call from start to end: connect, sign, send, answer a challenge, follow a redirect, read the answer.
- `src/wire.rs` holds what the parts share: the target, the headers and the body before they are sent.
- `src/auth/` has one file for each kind of authentication.
- `added_headers` lists what Pirap adds to an order, for the Headers tab.
- `System` gives the trusted roots and the proxy settings. `Mac` reads them from macOS; a test passes its own to `Http::on`.

## What to know before you change it

- **HTTP/1.1 is written here** (`src/h1.rs`), on top of `httparse`. `hyper` cannot send the header names and the order that the user typed. HTTP/2 is the `h2` crate: it sends lower-case names, puts repeated names together, and always sends `:authority`, even when `Host` is turned off.
- **TLS is OpenSSL**, built into the app: it is the only library here that speaks TLS 1.0 and 1.1, which the Settings tab offers. The security level drops to 0 only when one of those two is on.
- `server_cipher_order` changes nothing. A TLS client sends its list, and the server alone decides whose order counts.
- A list of ciphers is the whole list: with only TLS 1.3 suites in it, TLS 1.2 and older are off, and the other way round.
- **Trust** comes from the keychain of the user, the administrator and macOS, read again after 5 minutes.
- **Proxy of macOS** comes from `scutil --proxy`: HTTP, HTTPS, SOCKS and the exceptions. A PAC file and automatic discovery are not read, so such a machine goes direct unless a proxy is also set by hand. Requests to this machine never use the proxy of macOS; a proxy set in the request does get them. SOCKS5 proxies look up the host name.
- **Strict reading** refuses these, which loose reading accepts: a line that ends without a carriage return, a space before the colon, a folded header, a header line that cannot be read (loose reading drops it), extra spaces in the status line, a status above 599, something before the status line, `Content-Length` twice, `Content-Length` together with `Transfer-Encoding`, a space after the size of a chunk, and a TLS connection that ends without its closing message.
- **A request is sent twice** only on a connection that was used before and then closed: always when the server cannot have read it (an HTTP/2 stream it refused), otherwise only for GET, HEAD, OPTIONS and TRACE.
- **A redirect** to another host or port, or from https to http, loses the login, the client certificate, and the `Authorization`, `Cookie` and `Host` that the user typed, unless the settings send them on. Another server learns only the origin in `Referer`.
- A connection that NTLM logged in is closed after the call and never lent to another request.
- `Answer::hops` holds every request before the last one: redirects and challenges.
- `Timings::first_byte` counts from the moment the request starts to go out. `lookup`, `connect` and `tls` are empty when a connection is used again.
