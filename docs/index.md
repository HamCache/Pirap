---
layout: home
title: "Pirap: an API client for macOS with no account, no cloud and no tracking"
titleTemplate: false
description: "An API client for macOS with no account, no cloud and no tracking. It sends HTTP and GraphQL requests, runs pm scripts, and keeps your work as files on your Mac."
faq:
  - q: What is Pirap?
    a: Pirap is a desktop API client for macOS, written in Rust. It sends HTTP and GraphQL requests, runs scripts, and keeps requests, environments and history as files in a folder you choose. Flows and load tests come in later versions.
  - q: Can I send requests with it?
    a: Yes, over HTTP, with a GraphQL body too. To try it without an API of your own, use the example collection. First steps shows how.
  - q: Does Pirap need an account or a cloud?
    a: No. Your work is a folder of YAML files on your Mac. You share it through git or any other tool that shares files.
  - q: Does Pirap send my data anywhere?
    a: Only where you send it. Pirap has no telemetry, no crash reports and no server of its own. It connects to the servers that your requests and scripts use, including sign-in servers, redirects and proxies. It asks before it downloads a script package from npm or JSR, and before a visualizer page loads a file from a host. It never pushes to git.
  - q: Can I move my Postman collections to Pirap?
    a: Not yet. The import of Postman v2.0, v2.1 and v3 collections is planned for version 0.3.0. Today you can export an environment as a Postman environment.
  - q: How does Pirap relate to axum-autodoc?
    a: They are sister projects. axum-autodoc is a published Rust crate that writes an OpenAPI document from plain axum handlers. Pirap is planned to import that document and call the API from version 0.3.0.

hero:
  name: Pirap
  text: "No\u00A0account. No\u00A0cloud. No\u00A0tracking."
  tagline: An API client for macOS that talks only to the servers you use. Requests, secrets and history are files on your Mac, beside your code.
  image:
    src: /logo.svg
    alt: Pirap logo, a messenger pigeon
    width: 256
    height: 256
  actions:
    - theme: brand
      text: Install
      link: /guide/install
    - theme: alt
      text: Why Pirap?
      link: /guide/why
    - theme: alt
      text: Status
      link: /guide/status
---

<div class="pi-home">

<Shot name="request" alt="The Request screen: a tree of collections, the request Create order with its Params tab, and its response with the status 201 Created, a JSON body and a passed test" caption="The Request screen, with sample data." />

<section aria-labelledby="folder">

<SectionHead id="folder" title="A folder, not an account">
Requests, environments, drafts and history are plain files. Switch git branch in any tool and the screen follows, with your unsaved drafts kept.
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
When a value looks like a credential, Pirap asks before it writes the value to a YAML file. Label it as secret, and it goes to a file that git ignores.
</SectionHead>

<Shot name="secret-save" alt="A window that asks whether to save the credential stripe_key in a workspace file, with the buttons Save as it is, Cancel, and Label as secret and save" caption="The warning before a credential is saved, with sample data." />

</section>

<section aria-labelledby="formats">

<SectionHead id="formats" title="Planned for 0.3.0: bring what you have">
Pirap will import and export these formats, and list what could not be converted each time.
</SectionHead>

<FormatChips />

</section>

<section aria-labelledby="autodoc">

<SectionHead id="autodoc" title="Planned for 0.3.0: work with axum-autodoc">
<a href="https://axum-autodoc.hamcache.work/">axum-autodoc</a> writes the OpenAPI document from plain axum handlers. Pirap will import it, with its WebSockets, event streams and webhooks.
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
An AI program you already have, such as Claude Code, will write requests, send them and build flows in Pirap. At first it will ask before it sends or changes something, and Pirap's tools will never show it a secret. It stays off until you choose it.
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
