---
title: Mock servers
description: A Pirap mock server runs on your computer and answers your app with the responses you choose. Make one from OpenAPI, Bruno, Postman, HAR or a collection.
planned: 7
faq:
  - q: Does a mock server need an account or the internet?
    a: No. It runs on your computer. It contacts another server only when you choose to pass on requests without a route.
  - q: Can another computer or a phone call my mock?
    a: Not in this version. A mock listens on your computer only. An Android emulator and a Docker container on the same computer can call it.
  - q: Can I bring a mock server from Postman?
    a: Yes, when it was made from a collection. Pirap makes the routes from the examples saved in the collection file. Postman keeps the delay and the matching options online, so you set those again. From a JavaScript mock, Pirap brings only the routes.
  - q: Can a mock run a script or remember data?
    a: No. A mock returns the responses you wrote. The only thing that changes a later answer is how many times a route was called.
  - q: Can I mock SSE, WebSocket, gRPC or Kafka?
    a: Not in this version. A mock answers HTTP requests, and GraphQL over HTTP.
---

# Mock servers

A mock server stands in for an API. Your app calls it at an address such as `http://localhost:4010` and gets the responses you chose. Use one before the real API is ready, or to see how your app behaves when a server is slow, returns an error or does not answer.

<Shot name="mock-route" alt="The mock Shop API with the route GET /orders/:id open: two responses with conditions, a default response, and the body of the response Not found" caption="Design draft of a route with three responses." />

## Make a mock

1. Open the **Mock Server** menu, just above MCP and Settings.
2. Select **New mock**.
3. Choose what to start from.
4. Check the name and the port, then select **Create**.

| Start from | What you get |
| --- | --- |
| A file | The routes of an OpenAPI 3.0, 3.1, 3.2 or Swagger 2.0 document, a Bruno mock file, the saved examples of a Postman or Bruno collection, or a HAR recording |
| A collection | One route for each HTTP or GraphQL request. Pirap uses the saved examples first, then the last response in History. Without either, the route answers `{}` and says that it has no response yet |
| Nothing | An empty mock. You add the routes |

You can also add one response at a time: send a request, then add its response to a mock.

The files of a mock go into git. When you add a real response, Pirap leaves out `Set-Cookie` and puts made-up values in place of tokens and other credentials. You see each one before you save, and can keep the real value.

Pirap drops the host from each address and keeps the path. <code v-pre>{{base_url}}/orders/{{id}}</code> becomes `/orders/:id`.

<Shot name="mock-new" alt="The New mock window with three choices to start from: a file, a collection or nothing" caption="Design draft of the New mock window." />

## Start and stop

A mock starts only when you select **Start**. Several mocks can run at once. A mock that you start stops when you close Pirap, open another workspace or delete the mock. From version `0.7.0`, one that an AI program starts through [MCP](./mcp#edit-load-test-and-delete) follows other rules.

The port is saved in the mock's file, so everyone on the team uses the same one. If another program uses the port, Pirap names that program when it can, and offers the next port for this time only.

A mock that you start answers with what you see on the screen, including edits you have not saved. You do not have to start it again after a change. From version `0.7.0`, one that an AI program starts uses the saved files.

## How a route is chosen

Pirap looks at the method and the path.

- An exact path wins over a variable. `/orders/latest` wins over `/orders/:id`.
- `/orders` and `/orders/` are the same route.
- `HEAD` uses the response of `GET`, without the body.
- Pirap answers the `OPTIONS` request that a browser sends first.

## How a response is chosen

A route can have several responses. Pirap checks the ones with conditions from top to bottom and uses the first that fits. When none fits, it uses the default response at the bottom.

A condition can look at:

- a part of the path, a query parameter or a header
- a value in a JSON body, or the whole body
- how many times the route was called

With the last one you can make a route fail twice and then work, to test a retry.

The comparisons are equals, is not, contains, lacks, matches a pattern, above, below, exists, missing and one of. You choose whether all the conditions must be true or just one.

Your app can also ask for a response by name or status with the headers `x-mock-response-name` and `x-mock-response-code`, as it does with Postman. These headers come before the conditions.

## Put values of the request in a response

Type <code v-pre>{{</code> in the body or in a header to choose a value.

```json
{
  "id": "{{$request.path.id}}",
  "customer": {{$request.body.customer}},
  "trace_id": "{{$guid}}"
}
```

Values come from `$request.path`, `$request.query`, `$request.header` and `$request.body`, and from the random variables that requests have, such as <code v-pre>{{$guid}}</code>.

A mock does not read your environments. The answer stays the same when you switch environment, and a secret cannot leave through a mock.

## Slow responses and errors

Set a delay for one response, or a delay for the whole mock. It is a fixed time or a range, up to 60 seconds. A response can also cut the connection without an answer.

## Requests without a route

At first Pirap answers `404` and names the method, the path and the routes that exist.

In **Settings** of the mock you can send these requests to a real server instead. You type its address. You can then mock a few routes and let the real server answer the rest. Pirap passes the request on as it came and adds no secrets of its own.

## See what came in

The **Requests** tab lists the last 500 requests of each mock. Select one to see each response Pirap considered, the condition that did not fit and the value it got instead. From there you can make a route or open it as a request.

<Shot name="mock-requests" alt="The Requests tab: seven requests, and the reason why one was answered with Not found" caption="Design draft of the Requests tab, with sample data." />

The list stays in memory. It is not written to a file or to History, and it is gone when Pirap closes. Secrets and values that look like a credential show as `***`.

## Who can call a mock

- **Programs on this computer** can always call it.
- **Pages served from `localhost`** can always call it.
- **Other websites** get `403` until you add them in **Settings** of the mock. Without this rule, any site you open could read your mock. A request from another website that does not say where it comes from, such as an image tag, always gets `403`.

The address of the real server and the list of websites are in the mock's file, so they can arrive with a commit of someone else. Pirap asks you before it uses an address or a site that you did not type yourself.

## Examples

An example is a saved response of a request, with the request that caused it. Examples are on the **Examples** tab of a request.

- Save the response you just got with **Save as example**.
- Imports from Postman, Bruno and OpenAPI bring their examples along.
- A mock made from an example keeps its own copy. When the example changes, Pirap shows a mark and the difference. You decide which one to keep.

An example keeps variables such as <code v-pre>{{token}}</code> as you wrote them, not their values. If a saved response has a token or a password in it, Pirap puts a made-up value in its place and shows you each one before you save. You can choose to keep the real value.

## When the OpenAPI document changes

Select **Read document again**. Pirap shows what would be added, what changed and what is gone before you update.

Responses you edited stay as they are. Pirap does not delete a route that is gone from the document.

## Limits

| What happens | What the app gets |
| --- | --- |
| The request body is over 10 MB | `413` |
| The headers are over 64 KB | `431` |
| More than 256 connections are open | `503` |
| The real server does not answer within 30 seconds | `504` |
| The real server cannot be reached | `502` |

## Files

Each mock is a folder in `pirap/mocks/`, with one file for its settings and one file for each route. Two people can edit different routes without a conflict in git. Examples are in a file beside their request.

You can save a mock as a file that Bruno can open. Pirap lists what that format cannot hold.

## Common questions

<Faq />
