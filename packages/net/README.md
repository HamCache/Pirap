# net

The adapter that sends requests. `Http` implements the `Sender` port of `application`.

- An order comes with every variable filled in. `net` signs it, sends it, follows redirects and answers a challenge, because a signature depends on the final target.
- `src/run.rs` is one call from start to end: connect, sign, send, answer a challenge, follow a redirect, read the answer.
- `src/wire.rs` holds what the parts share: the target, the headers and the body before they are sent.
- `src/auth/` has one file for each kind of authentication.
- `added_headers` lists what Pirap adds to an order, for the Headers tab. It and `Draft` share `Framing`, so the list and the request cannot differ on `Content-Length` and `Transfer-Encoding`.
- `System` decides whether a certificate is trusted and gives the proxy settings. `Mac` asks macOS; a test passes its own to `Http::on`, with `check_like_macos` and its own roots.

## What to know before you change it

- **HTTP/1.1 is written here** (`src/h1.rs`), on top of `httparse`. `hyper` cannot send the header names and the order that the user typed. HTTP/2 is the `h2` crate: it sends lower-case names, puts repeated names together, and always sends `:authority`, even when `Host` is turned off.
- **TLS is OpenSSL**, built into the app: it is the only library here that speaks TLS 1.0 and 1.1, which the Settings tab offers. The security level drops to 0 only when one of those two is on.
- `server_cipher_order` changes nothing. A TLS client sends its list, and the server alone decides whose order counts.
- A list of ciphers is the whole list: with only TLS 1.3 suites in it, TLS 1.2 and older are off, and the other way round. A cipher without encryption or without a server certificate is refused.
- **Trust** is decided by macOS (`SecTrust`) for the chain that OpenSSL received, on every new connection and before the client certificate goes out. The trust settings of the user, the administrator and macOS all count. So do Apple's own rules: a certificate must name the use "server" and last no longer than macOS allows. macOS may not download a missing certificate of the chain.
- **A proxy reached over TLS is always checked**, even when the request turns the check off. That setting is about the server of the request. The proxy gets its own login and every plain request.
- A client certificate, key or PFX is a regular file of at most 1 MB. A PFX may ask for so many rounds of hashing that opening it takes minutes: a stop ends the call at once, but the hashing itself runs on in the background until it is done.
- **Proxy of macOS** comes from `scutil --proxy`: HTTP, HTTPS, SOCKS and the exceptions. A PAC file and automatic discovery are not read, so such a machine goes direct unless a proxy is also set by hand. Requests to this machine never use the proxy of macOS; a proxy set in the request does get them. SOCKS5 proxies look up the host name.
- **Strict reading** refuses these, which loose reading accepts: a line that ends without a carriage return, a space before the colon, a folded header, a header line that cannot be read (loose reading drops it), extra spaces in the status line, a status above 599, something before the status line, `Content-Length` twice, `Content-Length` together with `Transfer-Encoding`, a space after the size of a chunk, and a TLS connection that ends without its closing message.
- With loose reading, a TLS connection that ends without its closing message ends the body too. If nothing else says where the body ends, `Answer::is_maybe_incomplete` is set, because anyone on the way can cut such a body. `Answer::is_body_cut` is something else: Pirap kept only the first 100 MB.
- **An answer that comes before the upload ends**: after a status below 300 the upload goes on until it is done, the server closes, or nothing goes out for 5 seconds. After any other status it stops at once. `curl` does the same. `Sent::body_size` counts the bytes given to the connection. Over HTTP/2 up to 64 KB of them may still wait to go out when the server ends the stream.
- **Opening a compressed body** happens away from the task that watches for a stop. Zstandard windows above 8 MB (RFC 9659) and large-window Brotli are refused. So is a body whose inner layers open to far more than the answer shows.
- **A shared HTTP/2 connection** is in doubt when a call on it ends without its answer. It gets one PING and 250 ms to reply before the next request may use it. If it stays silent, new requests open a new connection, and the calls still on it go on.
- **Streams of an HTTP/2 connection** are counted here (`Seat`), because `h2` lets a request above the server's limit wait without end. A request that finds no free stream opens another connection. Until the first answer the limit is not known, so a new connection carries one request.
- `h2` turns an error of the connection into text. `Overheard` in `src/h2.rs` keeps the TLS reason, such as a client certificate that the server requires, so that HTTP/2 and HTTP/1.1 give the same error.
- A server that answers `HTTP_1_1_REQUIRED` gets the request again over HTTP/1.1 when the choice is Automatic. A redirect to another origin starts with the user's choice again.
- **A request is sent twice** only when the server requires HTTP/1.1, as above, or on a connection that was used before and then closed: always when the server cannot have read it (an HTTP/2 stream it refused), otherwise only for GET, HEAD, OPTIONS and TRACE. The used connection may also be the HTTP/1.1 one that the request fell back to.
- **Where a body ends**: `Transfer-Encoding` decides before `Content-Length`. An empty value and `identity` say nothing, so the length counts. A connection whose answer had both headers is not used again, because another server on the way may have read it differently.
- **A redirect without a place** (no `Location`, an empty one or only a `#part`) is the answer. Nothing is sent again.
- **A redirect** to another host or port, or from https to http, loses the login, the client certificate, the `Authorization`, `Cookie` and `Proxy-Authorization` that the user typed, and every typed header named in `SendOrder::private_headers`, unless the settings send them on. A typed `Host` never goes along, whatever the settings say. The next request does not wait for the body of the redirect: the connection is kept only when the rest comes within 50 ms. Another server learns only the origin in `Referer`.
- **A login in the URL** is sent as Basic when nothing else writes `Authorization`. A typed header wins over it, and so does an Auth that writes that header. An API key in another header, the query or a cookie goes out beside it.
- **A final dot of a host** stays in the URL, in `Host` and in the DNS lookup. It is left out for TLS (the server name and the certificate) and for the proxy exceptions.
- **NTLM** logs in one connection, so the last message must go out on the connection that gave the challenge. When the server answers before it has read the body, the upload is finished first, with the 5 seconds of an early answer as its limit. A connection that does not stay open ends the call with an error that says so.
- A connection that NTLM logged in is closed after the call and never lent to another request.
- `Answer::hops` holds every request before the last one: redirects and challenges.
- `Timings::first_byte` counts from the moment the request starts to go out. `lookup`, `connect` and `tls` are empty when a connection is used again.
