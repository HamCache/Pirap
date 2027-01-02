---
layout: home
title: "Pirap: an API client for macOS, Windows and Linux with no account, no cloud and no tracking"
titleTemplate: false
description: "An API client for macOS, Windows and Linux with no account, no cloud and no tracking. Planned in Go with Wails and React. It will send requests, run pm scripts, and keep your work as files on your computer."
faq:
  - q: What is Pirap?
    a: Pirap is a desktop API client for macOS, Windows and Linux. It is in planning and has no download yet. It will be written in Go with Wails, React and TypeScript, and will keep requests, environments and history as files in a folder you choose.
  - q: Can I send requests with it?
    a: Not yet. Nothing is built. Requests come with version 0.2.0. The status page lists every phase.
  - q: Does Pirap need an account or a cloud?
    a: No. Your work is a folder of YAML files on your computer. You share it through git or any other tool that shares files.
  - q: Does Pirap send my data anywhere?
    a: By design, only where you send it. Pirap has no telemetry, no crash reports and no server of its own. It connects to the servers that your requests and scripts use, including sign-in servers, redirects and proxies. It asks before it downloads a script package from npm or JSR, and before a visualizer page loads a file from a host. It never pushes to git. From version 0.8.0, if you add an API key for the AI panel, it also sends your messages and what the AI opens to that provider.
  - q: Can I move my Postman collections to Pirap?
    a: That is planned for version 0.3.0, with the import of Postman v2.0, v2.1 and v3 collections.
  - q: How does Pirap relate to axum-autodoc?
    a: They are sister projects. axum-autodoc is a published Rust crate that writes an OpenAPI document from plain axum handlers. From version 0.3.0, Pirap imports that document and calls the API.

hero:
  name: Pirap
  text: "No\u00A0account. No\u00A0cloud. No\u00A0tracking."
  tagline: In planning, with no download yet. An API client for macOS, Windows and Linux that talks only to the servers you use. Requests, secrets and history are files on your computer, beside your code.
  image:
    src: /logo.svg
    alt: Pirap logo, a messenger pigeon
    width: 256
    height: 256
  actions:
    - theme: brand
      text: See the status
      link: /guide/status
    - theme: alt
      text: Why Pirap?
      link: /guide/why
---

<div class="pi-home">

<Shot name="request" alt="The Request screen: a tree of collections, the request Create order with its Params tab, and its response with the status 201 Created, a JSON body and a passed test" caption="The Request screen, in an earlier prototype with sample data." />

<section aria-labelledby="folder">

<SectionHead id="folder" title="A folder, not an account">
Requests, environments, drafts and history will be plain files. Switch git branch in any tool and the screen will follow, with your unsaved drafts kept.
</SectionHead>

<Split left="Workspace folder" right="What git sees">
<template #left>

```text
pirap/
  collections/
    orders/
      collection.yaml
      Create order.yaml
  environments/
    dev.yaml
    dev.secret
    staging.yaml
    staging.secret
  history/
  drafts/
```

</template>
<template #right>

**In git, as YAML**

- `collections/`, with one file for each request
- `dev.yaml` and `staging.yaml`, with the names of their secrets

**Never in git**

- `*.secret`: secret values
- `history/` and `drafts/`

</template>
</Split>

</section>

<section aria-labelledby="requests">

<SectionHead id="requests" title="Send, test, send again">
A script after the response can test it and keep a value for the next request. The <code>pm</code> commands are the ones that common Postman scripts use.
</SectionHead>

```js
pm.test('status is 200', () => pm.response.to.have.status(200));
const posts = pm.response.json();
pm.collectionVariables.set('post_id', posts[0].id);
```

[Requests](/guide/requests) and [Scripts](/guide/scripts) have the details.

</section>

<section aria-labelledby="credentials">

<SectionHead id="credentials" title="A question before a key reaches git">
When a value looks like a credential, Pirap will ask before it writes the value to a YAML file. Label it as secret, and it goes to a file that git ignores.
</SectionHead>

<Shot name="secret-save" alt="A window that asks whether to save the credential stripe_key in a workspace file, with the buttons Save as it is, Cancel, and Label as secret and save" caption="The warning before a credential is saved, in an earlier prototype with sample data." />

</section>

<section aria-labelledby="formats">

<SectionHead id="formats" title="Bring what you have">
From version 0.3.0, Pirap imports these formats, shows you everything before it saves, and lists what it could not convert. <a href="/guide/import-export">Import and export</a> has the details.
</SectionHead>

<FormatChips />

<Shot name="import-ready" alt="The import window with a Postman collection read: a tree of folders and requests with ticks, and a choice of where to put them" caption="A Postman file before the import, with sample data. Picture from an earlier prototype." />

</section>

<section aria-labelledby="streams">

<SectionHead id="streams" title="Watch a stream or a socket">
From version 0.3.0, <a href="/guide/realtime">server-sent events and WebSocket</a> messages appear as they arrive, in a list you can search.
</SectionHead>

<Shot name="websocket" alt="A connected WebSocket request with sent and received messages in the list" caption="A connected WebSocket, with sample data. Picture from an earlier prototype." />

</section>

<section aria-labelledby="autodoc">

<SectionHead id="autodoc" title="Work with axum-autodoc">
<a href="https://axum-autodoc.hamcache.work/">axum-autodoc</a> writes the OpenAPI document from plain axum handlers. From version 0.3.0, Pirap imports it, with its WebSockets, event streams and webhooks.
</SectionHead>

<Split left="src/main.rs" right="In Pirap">
<template #left>

```rust
let app = ApiRouter::new()
    .get("/users", list_users)
    .get("/users/{id}", get_user)
    .finish(());
```

</template>
<template #right>

1. Import `localhost:3000/openapi/json`.
2. Pick an environment.
3. Send.

</template>
</Split>

</section>

<section aria-labelledby="load">

<SectionHead id="load" title="Planned for 0.6.0: load tests in k6 words">
Executors, stages and thresholds will keep their k6 names, and you will be able to write, run, import and export k6 scripts.
</SectionHead>

<Shot name="load-test" alt="The Load test screen: a ramping-vus plan with live charts for requests per second, response time and errors" caption="Design draft of the Load test screen. The numbers are simulated." />

</section>

<section aria-labelledby="ai">

<SectionHead id="ai" title="Planned for 0.8.0: say what you want">
An AI will write requests, send them and build flows in Pirap. You will choose the provider and use your own API key. At first it will ask before it sends or changes something, and Pirap's tools will show it a secret as `***`. It stays off until you choose a provider and agree.
</SectionHead>

<Shot name="ai" alt="The AI panel beside a request: the steps it did, and a card that asks before it sends POST /orders/1043/cancel to localhost:3000" caption="Design draft of the AI panel." />

[AI in the app](/guide/ai) has the details. Through [MCP](/guide/mcp), planned for 0.7.0, you will also use Pirap from your own AI program.

</section>

<section aria-labelledby="also">

<SectionHead id="also" title="Also planned" />

<AlsoPlanned />

</section>

<section aria-labelledby="questions">

<SectionHead id="questions" title="Common questions" />

<Faq />

</section>

<CallToAction />

</div>
