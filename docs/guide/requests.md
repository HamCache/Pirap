---
title: Requests
description: Build and send HTTP, GraphQL, SSE and WebSocket requests in Pirap, with query params, 14 auth choices, headers, every common body type, scripts and per-request settings.
planned: 2
faq:
  - q: Which auth types does Pirap support?
    a: Bearer, Basic, API key, JWT Bearer, OAuth 2.0, OpenID Connect, Digest, OAuth 1.0, AWS Signature, NTLM, Hawk and Akamai EdgeGrid. A request can also inherit auth from its folder or collection, or send none. Client certificates for mutual TLS are in the Settings tab.
  - q: Can I stop a request that takes too long?
    a: Yes. The Send button becomes Stop until the response arrives. Stopping cancels it at once, but the server may already have received the request.
  - q: Can I turn off TLS certificate checks?
    a: Yes, for one request at a time, in its Settings tab. Pirap shows a warning while the check is off.
  - q: Can I change the order of requests in the sidebar?
    a: Yes. Drag a request, folder or collection, or press Option with the up or down arrow. The order is saved in the workspace files, so it is the same after a restart and for everyone who shares the folder.
  - q: Where are passwords typed in the Auth tab stored?
    a: In a *.secret file that stays out of git, not in the request's YAML file. If you type a key into a header, the URL or the body instead, Pirap warns you when you save.
---

# Requests

A request is one saved API call with its settings and scripts. Open as many as you like in tabs, edit each one as a draft, and save it when it is ready.

<Shot name="request" alt="The Request screen: a tree of collections, the request Create order with its Params tab, and its response with the status 201 Created, a JSON body and a passed test" caption="The Request screen after a request was sent, in an earlier prototype with sample data." />

## Collections

The sidebar shows your collections as a tree of folders and requests. Select **New** above the tree. Its menu makes a request of a [type](#request-types) you choose, a folder or a collection. **Example collection** makes one with ready requests to try, and from version `0.3.0` **Import…** [brings in files](./import-export) from other tools.

Right-click an item, or select its **…** button, for its menu:

- **Collection:** **Open**, **New request**, **New folder**, **Rename**, **Duplicate** and **Delete**.
- **Folder:** **Open**, **New request**, **New folder**, **Rename**, **Move to…** and **Delete**.
- **Request:** **Open**, **Rename**, **Duplicate**, **Move to…**, **Duplicate to…** and **Delete**.

**Rename** changes the name that Pirap shows. The file keeps its name. Two items of the same kind in one place cannot have the same name. **Delete** asks first. It deletes the drafts of the item too, and git can bring back only what you committed.

Drag an item to change its order, or to move a request or folder to another place. A line shows where it will land, and **Undo** appears after each move. You can also press <kbd>⌥</kbd><kbd>↑</kbd> or <kbd>⌥</kbd><kbd>↓</kbd>, or choose **Move to…** in the menu of a request or folder.

The order is saved in the workspace's YAML files, so it goes into git with your work. Which folders are open is remembered only on this computer.

### Move to another collection

A request or folder that moves to another collection takes the variables it uses with it. When variables go along or something changes, Pirap asks first and lists it:

- If the other collection has another value under the same name, the variable gets a new name, and the request sends the same value as before.
- Secret variables stay secret.
- Only saved values go. Pirap names the ones you have not saved.
- The window says when auth will come from the new place, and how many scripts will start or stop running.

**Duplicate to…** works the same way and leaves the original where it is.

## Request types

<Planned :phase="3" />

Version `0.2.0` sends HTTP and GraphQL requests. The other types come with version `0.3.0`.

Every request has a type. Choose it when you make the request, or with **Request type** beside the URL.

| Type | What it does | Tabs | In the tree |
| --- | --- | --- | --- |
| HTTP | Send once, get one answer | Params, Auth, Headers, Body, Script, Settings, Docs | The method |
| GraphQL | Ask for only the fields you need | Query, Params, Auth, Headers, Schema, Script, Settings, Docs | `GQL` |
| WebSocket | Send and receive on [one open connection](./realtime#websocket) | Message, Params, Auth, Headers, Script, Settings, Docs | `WS` |
| SSE | Listen to [events from a server](./realtime#server-sent-events) | Params, Auth, Headers, Body, Script, Settings, Docs | `SSE` |
| gRPC | Call a method | Auth, Metadata, Script, Settings, Docs | `gRPC` |
| Kafka | Send to a topic, or read from it | Auth, Headers, Script, Settings, Docs | `KAFKA` |

When you change the type of a request, a line under the URL says what is kept and what is lost when you save. **Undo** goes back to the type before.

## Tabs and drafts

Select a request once to preview it in a tab that the next preview replaces. Double-click it, or edit it, to keep the tab. A folder or a collection opens the same way. **Open** in the menu of any of them, or <kbd>Enter</kbd> on the one you are previewing, keeps its tab too.

| Key | Action |
| --- | --- |
| <kbd>⌘</kbd><kbd>T</kbd> | Open a new request |
| <kbd>⌘</kbd><kbd>W</kbd> | Close the tab |
| <kbd>⌃</kbd><kbd>⇥</kbd> | Go to the next tab |
| <kbd>⌃</kbd><kbd>⇧</kbd><kbd>⇥</kbd> | Go to the previous tab |
| <kbd>⌘</kbd><kbd>S</kbd> | Save |
| <kbd>⌘</kbd><kbd>K</kbd> | Search requests and environments |
| <kbd>⌘</kbd><kbd>⇧</kbd><kbd>I</kbd> | [Import](./import-export) |

An edited request is a [draft](./git#drafts) until you save it. **View changes** compares it with the saved file, and **Restore** goes back to that file. A new request has **Save to collection**, and until then it is under **Drafts** in the sidebar.

If a value looks like a credential, Pirap [asks before it saves](./secrets#secrets-in-requests).

## Send and stop

Select **Send**, or press <kbd>⌘</kbd><kbd>↩</kbd>. While Pirap waits for the response, the same button becomes **Stop**. Select it to end the request, or press <kbd>⌘</kbd><kbd>.</kbd>. Each tab sends and stops on its own, so you can keep working in another one.

Stopping cancels the request at once and skips the post-response script. On HTTP/1.1 the connection closes, and on HTTP/2 only that request's stream ends. The server may already have received the request, so check before you send a `POST` again.

If a variable or a field has no value, Pirap sends nothing. It lists what is missing, with a button that opens the place to fill in. [When a request fails](./request-problems) explains the other messages.

### The question before a secret goes to a new host

The first time a request sends a secret, a client certificate or a file you chose to a host, Pirap shows what goes where. It also asks before these go out:

- What a script can send after it read a secret, a cookie or the response of another server.
- Saved cookies, when the request goes through a custom proxy, its own or an inherited one, or does not check the server's certificate.

**Approve and send** sends the request, and Pirap remembers the answer for that secret, host and environment. **Don't send** sends nothing.

<Shot name="secret-host" alt="A question that names the secret api_token, where it comes from and the host collect.example.net, with the buttons Approve and send and Don't send" caption="The question before a secret goes to a new host, in an earlier prototype with sample data." />

## Read the response

The response shows its status, time and size, and has these tabs:

- **Body** shows the content as **Raw**, **Pretty** or **Preview**. Preview shows pictures and Markdown. An SVG picture is drawn without opening any file it names. The **Language** menu sets the colours for JSON, XML, HTML, JavaScript, GraphQL, Markdown or plain text, and **Wrap** breaks long lines. You can search the body with <kbd>⌘</kbd><kbd>F</kbd>, copy it or save it to a file.
- **Headers** lists the headers of the response.
- **Cookies** lists the cookies the server set.
- **Tests** lists the results of the tests in your [scripts](./scripts).
- **Visualize** shows [a page that a script made](./scripts#visualizer).

Pirap does not wrap the lines of a body over 1 MB. It does not show a body over 20 MB, but you can save it to a file. It keeps the first 100 MB of a body.

## See the current value

Point at a <code v-pre>{{variable}}</code> in any field to see its value and where it comes from. You can also put the cursor in the name and press <kbd>⌥</kbd><kbd>↩</kbd>. A variable with no value is shown in red. Secret values stay hidden until you select the eye button.

<Shot name="variable" alt="A card under the base_url variable with two values: the one of the collection Orders is overridden, and the one of the environment dev is in use" caption="The card that opens when you point at a variable, in an earlier prototype with sample data." />

The card has three boxes, in the order that wins: the active [environment](./environments), **Collection Vars** and **Global**, for values that every collection can use. Each has its own copy button and is marked **In use** or **Overridden**. When no environment is active, the card says so in place of the first box. A field that belongs to no collection has no **Collection Vars** box.

Type in a box to change the value. Press <kbd>↩</kbd> to save it to the file or <kbd>esc</kbd> to leave it. **Undo** puts the old value back. If a script set the value, the card says so, and **Clear it** removes the script's value.

### Values that Pirap makes

These names get a new value each time you send:

| Name | Value |
| --- | --- |
| <code v-pre>{{$guid}}</code>, <code v-pre>{{$randomUUID}}</code> | A new ID |
| <code v-pre>{{$timestamp}}</code> | The current time in seconds |
| <code v-pre>{{$isoTimestamp}}</code> | The current time as text, in ISO 8601 |
| <code v-pre>{{$randomInt}}</code> | A whole number from 0 to 1000 |
| <code v-pre>{{$randomBoolean}}</code> | `true` or `false` |
| <code v-pre>{{$randomAlphaNumeric}}</code> | One letter or digit |

Other names that Postman makes, such as <code v-pre>{{$randomEmail}}</code>, have no value in Pirap.

## Params

The Params tab lists the query parameters in a table. The table and the URL follow each other. Clear a row's checkbox to leave it out without deleting it. Path variables such as `:id` get rows of their own. **Bulk edit** shows the same rows as text, and **Back to the table** returns.

The tables for headers and form fields work the same way:

- Paste several lines of `name: value`, or cells from a spreadsheet, and each line becomes a row.
- <kbd>⌥</kbd><kbd>↑</kbd> and <kbd>⌥</kbd><kbd>↓</kbd> move a row.
- <kbd>⌘</kbd><kbd>Z</kbd> brings back a row you deleted.
- **Description** is a note for you. It is not sent.

## Auth

Pick a type, and the form shows its fields.

<Shot name="request-auth" alt="The Auth tab with Bearer Token selected, the variable api_token in the Token field and Bearer in the Prefix field" caption="The Auth tab, in an earlier prototype with sample data." />

| Type | Use it for |
| --- | --- |
| Inherit | The auth of the nearest folder or the collection |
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

For OAuth 2.0 and OpenID Connect, **Get new token** opens your browser when the service needs you to sign in. Pirap can refresh the token when it expires.

The service sends its answer to the **Callback URL**. It is `http://127.0.0.1:7473/callback` at first. Register that address with the service. You can type another one, but it must be an `http` address on this computer. Pirap waits 5 minutes for you to sign in. **Forget token** removes the token from this computer. A token belongs to the environment you got it in, and Pirap does not use it in another one.

Passwords, keys and tokens in this tab go to a [`*.secret` file](./secrets), not to the YAML file.

## Headers

Your headers are in the same kind of table. Pirap also adds some, such as `Host` and `User-Agent`. **Show automatic** lists them. Clear a checkbox to leave a header out, or add a row with the same name to send your own value.

A header set is a group of headers that every request in the workspace can use. Under **Header set**, **Save checked rows as a set** makes one and **Add from a saved set** adds its rows. **Manage header sets** renames or deletes them.

## Body

Choose none, `form-data`, `x-www-form-urlencoded`, `raw` or `binary`. In version `0.2.0`, **GraphQL** is a choice here too. From version `0.3.0`, it is a [request type](#request-types) of its own.

- `raw` can be JSON, text, JavaScript, HTML or XML. JSON can have comments, and Pirap takes them out when it sends. **Format** lays the JSON out again.
- `form-data` rows can hold text or a file.
- `binary` sends one whole file.

Pirap sets `Content-Type` from the body, and you can type another one. Pirap sends a file only after you choose it on this computer, so a teammate chooses it again on theirs.

## GraphQL

GraphQL has two editors, one for the query and one for its variables. From version `0.3.0`, they are in a **Query** tab. **Load schema** asks the server for its schema, and the query editor then suggests fields from it. From version `0.3.0`, a **Schema** tab shows what the server offers. **Load again** gets the newest one. The schema is in memory only, so load it again after you start Pirap. It can be up to 16 MB. **Operation name** is needed only when the query has more than one operation.

<Shot name="graphql" alt="A GraphQL request with its query and its variables in the Query tab" caption="The Query tab of a GraphQL request. Picture from an earlier prototype." />

## Script

Code that runs before the request and after the response. See [Scripts](./scripts).

## Settings

These apply to one request and start at a default you can restore with **Reset to defaults**.

<Shot name="request-settings" alt="The Settings tab with the HTTP version, timeout, proxy and cookies under Connection, and four options under Redirect" caption="The Settings tab, in an earlier prototype with sample data." />

| Group | What you can set | At first |
| --- | --- | --- |
| **Connection** | HTTP version, timeout and saved cookies | Automatic version, no time limit, cookies on |
| **Redirect** | Whether to follow redirects, how many, and what to keep | Follows up to 10. `Authorization` is not sent to another host |
| **URL and response parsing** | Automatic URL encoding and strict HTTP parsing | Encoding on, strict parsing off |
| **Proxy** | The one of the folder or collection, the one of this computer, none, or your own | The one of the folder or collection. When neither sets one, the one of this computer |
| **TLS** | Certificate check, client certificate, protocol versions and cipher suites | Check on, TLS 1.0 and 1.1 off |

### Your own proxy

Choose **Custom** and type the address. It can start with `http`, `https`, `socks5` or `socks5h`. Without one of these, Pirap uses `http`.

Put the user name and the password in their own fields, not in the address. The password is stored like the ones in the Auth tab.

**Hosts that skip the proxy** takes a list with commas between the hosts. An entry can be a host, a host with a port, all the hosts under a name such as `*.internal`, or a network range such as `10.0.0.0/8`.

## Docs

A description in Markdown, saved with the request. The editor has a toolbar, and shows the text, the preview or both with **Write**, **Preview** and **Split**. An empty description of a collection offers **Start from a template**. A preview does not load pictures. A web link opens in your browser, and a `mailto:` link opens in your mail app.

## Settings of a collection or a folder

Select a collection or a folder in the sidebar to open its page. What you set there applies to the requests inside it. Save the page with <kbd>⌘</kbd><kbd>S</kbd>.

| Tab | What it holds | Collection | Folder |
| --- | --- | --- | --- |
| **Overview** | Version, counts and docs | Yes | No |
| **Headers** | Headers sent with every request inside | Yes | Yes |
| **Vars** | Variables for the requests inside | Yes | Yes |
| **Auth** | The auth that requests inherit | Yes | Yes |
| **Script** | Scripts that run around every request inside | Yes | Yes |
| **Presets** | The method and URL a new request starts with | Yes | In **Settings** |
| **Proxy** | The proxy that requests inherit | Yes | In **Settings** |
| **Client Certificates** | Certificates to use, by host | Yes | No |
| **Secrets** | Every secret of the collection, and which ones have no value here | Yes | No |
| **Docs** | A description in Markdown | In **Overview** | Yes |
| **Settings** | The name, the location, the presets and the proxy | No | Yes |

- A header of the request wins over the same header of a folder, and a folder wins over the collection.
- A variable of the active environment wins over one of a folder, and a folder wins over the collection.
- A value in **Vars** that a [script](./scripts#where-values-go) set is marked **This computer only**, or **Secret** when it is kept as one. **Save to environment** beside it puts the value in the file of the collection or folder. A secret stays out of that file.
- **Bulk edit** in **Vars** shows one variable on each line, as `name: value`. A line that starts with `#` is turned off. A secret shows as `***`, and it keeps its value unless you type over it.
- The name of a folder in **Settings** follows the rules of the sidebar: it cannot be empty or the same as a folder beside it.

### Client certificates

Each row of **Client Certificates** has a host and its files: a certificate with its key in PEM, or one PFX file. Pirap uses the first row that fits, and only for `https`. A certificate set on the request itself comes first.

`*.pay.test` fits every host under `pay.test`, but not `pay.test` itself. You can add a port.

The paths and passphrases of client certificates stay on this computer, so a teammate chooses the files again on theirs.

## Cookies

Pirap saves the cookies that servers send and sends them back to the same hosts. Every collection in the workspace shares them, and they stay out of git.

Select **Cookies** at the bottom of the window to see them by domain. You can add, edit and delete cookies there. **Undo** brings back the last deletion until you close the window or delete something else. To send a request without them, turn off **Use saved cookies** in its Settings tab.

Pirap keeps up to 3,000 cookies, up to 180 for a domain, and each can be up to 4,096 bytes.

## Dev Tools

Press <kbd>⌥</kbd><kbd>⌘</kbd><kbd>I</kbd>, or select **Dev Tools** at the bottom of the window.

- **Console** shows what your scripts print with `console.log`. You can go from a message to its line when the script is in the request itself, not in its folder or collection. You can filter by **Log**, **Warning** and **Error**. Console keeps the last 5,000 messages.
- **Network** lists the last 1,000 requests: the ones you send, and those from scripts, for OAuth 2.0 tokens and for GraphQL schemas. Package downloads are not in it. You can filter by **Error** and **Script**. The details show the headers and the time of each part, and **Open request** goes to the request.
- **Performance** shows the CPU and memory that Pirap itself used in the last 60 seconds. It measures only while it is open.

Secrets show as `***`. The lists are only in memory, so they are gone when you quit.

<Shot name="dev-network" alt="The Network tab of Dev Tools under a request: five requests with their method, URL, status, what started them, time and size" caption="The Network tab of Dev Tools, in an earlier prototype with sample data." />

## Common questions

<Faq />
