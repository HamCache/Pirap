---
title: Requests
description: Build and send HTTP and GraphQL requests in Pirap, with query params, 14 auth choices, headers, every common body type, scripts and per-request settings.
planned: 2
faq:
  - q: Which auth types does Pirap support?
    a: Bearer, Basic, API key, JWT Bearer, OAuth 2.0, OpenID Connect, Digest, OAuth 1.0, AWS Signature, NTLM, Hawk and Akamai EdgeGrid. A request can also inherit auth from its collection or send none. Client certificates for mutual TLS are in the Settings tab.
  - q: Can I stop a request that takes too long?
    a: Yes. The Send button becomes Stop until the response arrives. Stopping cancels it at once, but the server may already have received the request.
  - q: Can I turn off TLS certificate checks?
    a: Yes, for one request at a time, in its Settings tab. Pirap shows a warning while the check is off.
  - q: Can I change the order of requests in the sidebar?
    a: Yes. Drag a request, folder or collection, or press Option with the up or down arrow. The order is saved in the workspace files, so it is the same after a restart and for everyone who shares the folder.
  - q: Why can't I delete a flow's collection?
    a: It belongs to the flow. Delete the flow in the Flows menu, and its collection goes with it.
  - q: Where are passwords typed in the Auth tab stored?
    a: In a *.secret file that stays out of git, not in the request's YAML file. If you type a key into a header, the URL or the body instead, Pirap warns you when you save.
---

# Requests

A request is one saved API call with its settings and scripts. Open as many as you like in tabs, edit each one as a draft, and save it when it is ready.

<Shot name="request" alt="The Request screen with seven tabs: Params, Auth, Headers, Body, Script, Settings and Docs" caption="Design draft of the Request screen." />

## Collections

The sidebar shows your collections as a tree of folders and requests. A collection made for a [flow](./flows) is in the same tree. It has a different icon and the word "Flow".

Right-click an item for its menu:

- **Collection:** new request, new folder, settings, rename, duplicate, export and delete.
- **Folder:** new request, new folder, settings, rename, **Move to…** and delete.
- **Request:** open, rename, duplicate, copy as cURL, **Move to…** and delete.

A flow's collection and its requests have shorter menus, with **Open in Flows**. You cannot delete them here: **Delete** is grey and says to use the Flows menu.

Drag an item to change its order or move it to another folder or collection. A line shows where it will land, and **Undo** appears after each move. You can also press <kbd>⌥</kbd><kbd>↑</kbd> or <kbd>⌥</kbd><kbd>↓</kbd>, or choose **Move to…** in the menu of a request or folder.

- The order is saved in the workspace's YAML files, so it goes into git with your work. Which folders are open is remembered only on this computer.
- A request that moves to another collection takes the variables it uses with it.
- Requests in a flow's collection follow the order of its canvas, so you change them in the Flows menu.

## Send and stop

Select **Send**, or press <kbd>⌘</kbd><kbd>↩</kbd>. While Pirap waits for the response, the same button becomes **Stop**. Select it to end the request, or press Command and the period key. Each tab sends and stops on its own, so you can keep working in another one.

Stopping cancels the request at once and skips the post-response script. On HTTP/1.1 the connection closes, and on HTTP/2 only that request's stream ends. The server may already have received the request, so check before you send a `POST` again.

## See the current value

Point at a <code v-pre>{{variable}}</code> in any field to see its value in the active [environment](./environments) and where it comes from. A variable with no value is shown in red. Secret values stay hidden until you select the eye button.

<Shot name="variable" alt="A card over the base_url variable that shows its current value and where the value comes from" caption="Design draft: the card that opens when you point at a variable." />

## Params

The Params tab lists the query parameters in a table. Clear a row's checkbox to leave it out without deleting it. Path variables such as `:id` get rows of their own. **Bulk edit** shows the same rows as text.

## Auth

Pick a type, and the form shows its fields.

<Shot name="request-auth" alt="The Auth tab with Bearer Token selected and an access token variable in the Token field" caption="Design draft of the Auth tab." />

| Type | Use it for |
| --- | --- |
| Inherit from parent | The auth of the collection or folder |
| No Auth | Sending no credentials |
| Bearer Token | A token in the `Authorization` header |
| Basic Auth | A username and password |
| API Key | A key in a header, the query or a cookie |
| JWT Bearer | A token that Pirap creates and signs when you send |
| OAuth 2.0 | Authorization code with or without PKCE, client credentials, password, and implicit |
| OpenID Connect | URLs read from the discovery document |
| Digest Auth | Servers that answer with a challenge first |
| OAuth 1.0 | Signing with a consumer key and a token |
| AWS Signature | Signature Version 4 |
| NTLM | Windows sign-in |
| Hawk | Signing with a MAC |
| Akamai EdgeGrid | Akamai APIs |

## Headers

Your headers are in the same kind of table. Pirap also adds some, such as `Host` and `User-Agent`. **Show automatic** lists them, and most can be turned off. A preset adds several headers at once.

## Body

Choose none, `form-data`, `x-www-form-urlencoded`, `raw`, `binary` or GraphQL. Raw bodies can be JSON, text, JavaScript, HTML or XML. `form-data` rows can hold a file.

## Script

Code that runs before the request and after the response. See [Scripts](./scripts).

## Settings

These apply to one request and start at a default you can restore.

<Shot name="request-settings" alt="The Settings tab with HTTP version, timeout, proxy, cookies and redirect options" caption="Design draft of the Settings tab." />

- **Connection:** HTTP version, timeout, proxy and saved cookies. The proxy password is stored like the ones in the Auth tab
- **Redirects:** whether to follow them, how many, and what to keep
- **TLS:** certificate check, client certificate, protocol versions and cipher suites
- **Advanced:** automatic URL encoding and strict HTTP parsing

## Docs

A description in Markdown, saved with the request and exported with it.

## Common questions

<Faq />
