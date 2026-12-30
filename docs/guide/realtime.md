---
title: SSE, WebSocket and webhooks
description: Pirap is designed to follow server-sent events, chat over WebSocket and send sample webhooks, all read from an OpenAPI document or added by hand.
planned: 3
faq:
  - q: Can Pirap receive webhooks from the internet?
    a: No. It shows the webhooks a document describes and sends a sample to a URL you choose, such as your local server.
  - q: Does Pirap support gRPC?
    a: Not in version 1.0. It is planned for a later one.
---

# SSE, WebSocket and webhooks

Besides HTTP and GraphQL, Pirap opens event streams and WebSockets, and sends sample webhooks to your own server.

## Server-sent events

Select **Send** and each event appears as it arrives. The button becomes **Stop** until you stop the stream or the server closes it, and the events you received stay on the screen.

## WebSocket

Connect, send messages and read the replies in one conversation.

## Webhooks

A webhook is a request that an API sends to you. Pirap shows the ones an OpenAPI document describes. Send a sample to your own server to test the code that receives it.

## From axum-autodoc

All three are read from documents that [axum-autodoc](./axum-autodoc#what-pirap-reads) writes, so you do not add them by hand.

## Common questions

<Faq />
