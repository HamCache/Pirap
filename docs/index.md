---
layout: home
title: "Pirap: an API client for macOS that keeps everything in one folder"
titleTemplate: false
description: "Pirap is an API client for macOS, in development. It sends requests, chains them into flows, load tests them, and stores all of it as files in a folder you choose."
faq:
  - q: What is Pirap?
    a: Pirap is a desktop API client for macOS, planned in Rust. It sends API requests, chains them into flows, checks and load tests them, and stores everything as files in a folder you choose.
  - q: Can I download Pirap?
    a: Not yet. The design is agreed and the app is not built. Versions will be DMG files on GitHub Releases. The status page lists the phases and says what each one brings.
  - q: Does Pirap need an account or a cloud?
    a: No. Your work is a folder of YAML files on your Mac. You share it through git or any other tool that shares files.
  - q: Can I move my Postman collections to Pirap?
    a: That is the plan. Pirap is designed to import Postman v2.0, v2.1 and v3 collections and Postman environments, and to export v2.1 collections and environments.
  - q: How does Pirap relate to axum-autodoc?
    a: They are sister projects. axum-autodoc is a published Rust crate that writes an OpenAPI document from plain axum handlers. Pirap is designed to import that document and call the API.

hero:
  name: Pirap
  text: Your API client, in one folder.
  tagline: A desktop app for macOS that sends requests, chains them into flows and load tests them. Everything is a file in the folder you choose. In development, not released yet.
  image:
    src: /logo.svg
    alt: Pirap logo, a messenger pigeon
    width: 256
    height: 256
  actions:
    - theme: brand
      text: Why Pirap?
      link: /guide/why
    - theme: alt
      text: Status
      link: /guide/status
---

<div class="pi-home">

<Shot name="request" alt="The Request screen: a list of saved requests, a script editor with autocomplete, and a 201 Created response" caption="Design draft of the Request screen. The app is not built yet." />

<section aria-labelledby="folder">

<SectionHead id="folder" title="A folder, not an account">
Requests, environments, flows, tests and history are plain files. Switch git branch in any tool and the screen follows, with your unsaved drafts kept.
</SectionHead>

<Split left="Workspace folder" right="What git sees">
<template #left>

```text
pirap/
  workspace.yaml
  collections/
    orders/create-order.yaml
  environments/
    dev.yaml
    dev.secret
    dev.local
  flows/checkout/flow.yaml
  nfts/before-production.yaml
  loadtests/create-order.yaml
  history/
  drafts/
```

</template>
<template #right>

**In git, as YAML**

- Requests and environments
- Flows and NFTs
- Load tests

**Never in git**

- `*.secret`: secret values
- `*.local`: values set by scripts
- `history/` and `drafts/`

</template>
</Split>

</section>

<section aria-labelledby="formats">

<SectionHead id="formats" title="Bring what you have">
Every import and export lists what could not be converted, so you know what was left out.
</SectionHead>

<FormatChips />

</section>

<section aria-labelledby="autodoc">

<SectionHead id="autodoc" title="Designed to work with axum-autodoc">
<a href="https://axum-autodoc.hamcache.work/">axum-autodoc</a> writes the OpenAPI document from plain axum handlers. Pirap is designed to import it, with its WebSockets, event streams and webhooks.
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

<SectionHead id="load" title="Load tests in k6 words">
Executors, stages and thresholds keep their k6 names, and k6 scripts can be imported and exported.
</SectionHead>

<Shot name="load-test" alt="The Load test screen: a ramping-vus plan with live charts for requests per second, response time and errors" caption="Design draft of the Load test screen. The numbers are simulated." />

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
