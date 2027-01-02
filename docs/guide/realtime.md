---
title: SSE, WebSocket and webhooks
description: Follow server-sent events and chat over WebSocket in Pirap, with a list of messages you can search. Webhooks of an OpenAPI document are imported as requests.
planned: 3
faq:
  - q: How many messages does Pirap keep?
    a: The last 1,000 messages of a stream, up to 50 MB, until you close the tab. Nothing is written to disk.
  - q: Can Pirap receive webhooks from the internet?
    a: No. It imports the webhooks a document describes as requests, and you send one to a URL you choose, such as your local server.
---

# SSE, WebSocket and webhooks

Pirap opens event streams and WebSockets besides HTTP and GraphQL. Choose **SSE** or **WebSocket** as the [request type](./requests#request-types).

## Server-sent events

Paste the URL of an event stream and select **Send**. Each event appears in the **Events** tab as it arrives. The button becomes **Stop** until you stop the stream or the server closes it. The events stay on the screen.

An SSE request has the same tabs as an HTTP request. The **Handshake** tab of the answer shows the response headers. When the server answers with something that is not an event stream, select **Open as HTTP** to see the answer.

<Shot name="sse" alt="An SSE request that is receiving events, with the status Receiving, the number of events and a list of JSON events." caption="An event stream. Each event appears as it arrives. Picture from an earlier prototype." />

## WebSocket

Paste a `ws://` or `wss://` URL and select **Connect**. Write a message in the **Message** tab and select **Send message**. The **Messages** tab of the answer lists what you sent and what you received.

A message has one of three formats:

- **JSON** is checked and colored.
- **Text** is sent as you typed it.
- **Base64** sends binary data.

Select **Save message** to keep a message with the request. Saved messages are part of the request's YAML file.

<Shot name="websocket" alt="A connected WebSocket request, with a saved message in the Message tab and sent and received messages in the list." caption="A connected WebSocket, with one message sent and the replies below it. Picture from an earlier prototype." />

## The message list

- Search the messages, or show only **Sent** or **Received** ones.
- Select a message and copy it.
- **Clear** empties the list. The connection stays open.

Pirap keeps the last 1,000 messages, up to 50 MB, until you close the tab. It writes none of them to disk.

## Webhooks

A webhook is a request that an API sends to you. When you [import](./import-export) an OpenAPI document, its webhooks become requests in a folder of their own. Send one to your own server to test the code that receives it.

Pirap saves examples of a webhook, ready to send.

## From axum-autodoc

An OpenAPI document that [axum-autodoc](./axum-autodoc#what-pirap-reads) writes tells Pirap which operations are event streams, WebSockets and webhooks, so you do not add them by hand.

## Common questions

<Faq />
