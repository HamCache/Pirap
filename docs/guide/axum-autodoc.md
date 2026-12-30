---
title: Use Pirap with axum-autodoc
description: axum-autodoc writes an OpenAPI document from plain axum handlers. Pirap is designed to import it and call its HTTP, SSE, WebSocket and webhook operations.
planned: 3
faq:
  - q: Do I need Pirap to use axum-autodoc?
    a: No. axum-autodoc is a published crate that works alone, with its own documentation page and TypeScript client.
  - q: Do I need axum-autodoc to use Pirap?
    a: No. Pirap imports any OpenAPI 3.0, 3.1 or 3.2 document, and Swagger 2.0.
  - q: Which OpenAPI version should axum-autodoc serve for Pirap?
    a: Any of the three. axum-autodoc serves 3.2.0 by default, and Pirap is designed to read all three.
---

# Use Pirap with axum-autodoc

[axum-autodoc](https://axum-autodoc.hamcache.work/) is a Rust crate that turns plain axum handlers into an OpenAPI document. Pirap imports that document, so the requests you send match the code you wrote. The two are sister projects.

## Import a running app

Build your router with `ApiRouter`:

```rust
let app = ApiRouter::new()
    .get("/users", list_users)
    .get("/users/{id}", get_user)
    .finish(());
```

Start the app, then import this URL in Pirap:

```text
http://localhost:3000/openapi/json
```

Each operation becomes a request in a collection. The axum-autodoc [quick start](https://axum-autodoc.hamcache.work/guide/getting-started) has the full app.

## What Pirap reads

| In the document | In Pirap |
| --- | --- |
| Operations, parameters and bodies | Requests with example values |
| Security schemes | The matching [auth type](./requests#auth). Mutual TLS becomes the client certificate in the [Settings tab](./requests#settings) |
| `x-autodoc-websocket` | A [WebSocket](./realtime#websocket) request |
| A `text/event-stream` response | An [event stream](./realtime#server-sent-events) request |
| Other streams, such as `application/jsonl` | A request whose response is read line by line |
| `webhooks` | [Webhooks](./realtime#webhooks) you can read and send a sample of |

The matching axum-autodoc pages are [WebSockets](https://axum-autodoc.hamcache.work/guide/websockets), [Event streams](https://axum-autodoc.hamcache.work/guide/event-streams) and [Webhooks](https://axum-autodoc.hamcache.work/guide/webhooks).

## How it will be tested

Phase 3 is done when documents from axum-autodoc in OpenAPI 3.0, 3.1 and 3.2 import, and every operation in them answers: HTTP, SSE and WebSocket. A sample webhook must also reach a test receiver.

## Common questions

<Faq />
