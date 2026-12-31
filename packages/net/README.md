# net

The adapter that sends requests. `Http` implements the `Sender` port of `application`.

- An order comes with every variable filled in. `net` signs it, sends it, follows redirects and answers a challenge, because a signature depends on the final target.
- `src/wire.rs` holds what the parts share: the target, the headers and the body before they are sent.
- `src/auth/` has one file for each kind of authentication.
- TLS is OpenSSL, built into the app: it is the only library here that speaks TLS 1.0 and 1.1, which the Settings tab offers.
