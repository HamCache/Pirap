---
title: Requests
description: Build and send HTTP and GraphQL requests in Pirap, with query params, 14 auth choices, headers, every common body type, scripts and per-request settings.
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

<Shot name="request" alt="The Request screen: a tree of collections, the request Create order with its Params tab, and its response with the status 201 Created, a JSON body and a passed test" caption="The Request screen after a request was sent, with sample data." />

## Collections

The sidebar shows your collections as a tree of folders and requests. Select **New** above the tree to make a request, a folder or a collection. **Example collection** makes one with ready requests to try.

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

An edited request is a [draft](./git#drafts) until you save it. **View changes** compares it with the saved file, and **Restore** goes back to that file. A new request has **Save to collection**, and until then it is under **Drafts** in the sidebar.

If a value looks like a credential, Pirap [asks before it saves](./secrets#secrets-in-requests).

## Send and stop

Select **Send**, or press <kbd>⌘</kbd><kbd>↩</kbd>. While Pirap waits for the response, the same button becomes **Stop**. Select it to end the request, or press Command and the period key. Each tab sends and stops on its own, so you can keep working in another one.

Stopping cancels the request at once and skips the post-response script. On HTTP/1.1 the connection closes, and on HTTP/2 only that request's stream ends. The server may already have received the request, so check before you send a `POST` again.

If a variable or a field has no value, Pirap sends nothing. It lists what is missing, with a button that opens the place to fill in.

### The question before a secret goes to a new host

The first time a request sends a secret, a client certificate or a file you chose to a host, Pirap shows what goes where. It also asks before these go out:

- What a script can send after it read a secret, a cookie or the response of another server.
- Saved cookies, when the request goes through a custom proxy, its own or an inherited one, or does not check the server's certificate.

**Approve and send** sends the request, and Pirap remembers the answer for that secret, host and environment. **Don't send** sends nothing.

<Shot name="secret-host" alt="A question that names the secret api_token, where it comes from and the host collect.example.net, with the buttons Approve and send and Don't send" caption="The question before a secret goes to a new host, with sample data." />

## Read the response

The response shows its status, time and size, and has these tabs:

- **Body** shows the content as **Raw**, **Pretty** or **Preview**. Preview shows pictures and Markdown. An SVG picture is drawn without opening any file it names. You can search the body, copy it or save it to a file.
- **Headers** lists the headers of the response.
- **Cookies** lists the cookies the server set.
- **Tests** lists the results of the tests in your [scripts](./scripts).
- **Visualize** shows [a page that a script made](./scripts#visualizer).

A body that is too large to show can still be saved to a file. Pirap keeps the first 100 MB of a body.

## See the current value

Point at a <code v-pre>{{variable}}</code> in any field to see its value and where it comes from. You can also put the cursor in the name and press <kbd>⌥</kbd><kbd>↩</kbd>. A variable with no value is shown in red. Secret values stay hidden until you select the eye button.

<Shot name="variable" alt="A card under the base_url variable with two values: the one of the collection Orders is overridden, and the one of the environment dev is in use" caption="The card that opens when you point at a variable, with sample data." />

The card has a box for **Collection Vars** and one for the active [environment](./environments). When no environment is active, the second box is **Global**, for values that every collection can use. The card marks which value is **In use** and which is **Overridden**.

Type in a box to change the value. Press <kbd>↩</kbd> to save it to the file or <kbd>esc</kbd> to leave it. **Undo** puts the old value back. If a script set the value, the card says so, and **Clear it** removes the script's value.

Some values are made by Pirap each time you send. For example, <code v-pre>{{$guid}}</code> is a new ID, <code v-pre>{{$timestamp}}</code> is the current time in seconds, and <code v-pre>{{$randomInt}}</code> is a random number.

## Params

The Params tab lists the query parameters in a table. The table and the URL follow each other. Clear a row's checkbox to leave it out without deleting it. Path variables such as `:id` get rows of their own. **Bulk edit** shows the same rows as text, and **Back to the table** returns.

## Auth

Pick a type, and the form shows its fields.

<Shot name="request-auth" alt="The Auth tab with Bearer Token selected, the variable api_token in the Token field and Bearer in the Prefix field" caption="The Auth tab, with sample data." />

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

Passwords, keys and tokens in this tab go to a [`*.secret` file](./secrets), not to the YAML file.

## Headers

Your headers are in the same kind of table. Pirap also adds some, such as `Host` and `User-Agent`. **Show automatic** lists them. Clear a checkbox to leave a header out, or add a row with the same name to send your own value.

A header set is a group of headers that every request in the workspace can use. Under **Header set**, **Save checked rows as a set** makes one and **Add from a saved set** adds its rows. **Manage header sets** renames or deletes them.

## Body

Choose none, `form-data`, `x-www-form-urlencoded`, `raw`, `binary` or GraphQL.

- `raw` can be JSON, text, JavaScript, HTML or XML. JSON can have comments, and Pirap takes them out when it sends. **Format** lays the JSON out again.
- `form-data` rows can hold text or a file.
- `binary` sends one whole file.

Pirap sets `Content-Type` from the body, and you can type another one. Pirap sends a file only after you choose it on this computer, so a teammate chooses it again on theirs.

### GraphQL

Type the query and its variables in two editors. **Load schema** asks the server for its schema, and the query editor then suggests fields from it. **Operation name** is needed only when the query has more than one operation.

## Script

Code that runs before the request and after the response. See [Scripts](./scripts).

## Settings

These apply to one request and start at a default you can restore with **Reset to defaults**.

<Shot name="request-settings" alt="The Settings tab with the HTTP version, timeout, proxy and cookies under Connection, and four options under Redirect" caption="The Settings tab, with sample data." />

- **Connection:** HTTP version, timeout and saved cookies
- **Redirect:** whether to follow redirects, how many, and what to keep
- **URL and response parsing:** automatic URL encoding and strict HTTP parsing
- **Proxy:** the one of the folder or collection, the one of this Mac, none, or your own. The proxy password is stored like the ones in the Auth tab
- **TLS:** certificate check, client certificate, protocol versions and cipher suites

## Docs

A description in Markdown, saved with the request. The editor has a toolbar, and shows the text, the preview or both. A preview does not load pictures. A web link opens in your browser, and a `mailto:` link opens in your mail app.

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
- A value in **Vars** that a [script](./scripts#where-values-go) set is marked **This Mac only**, or **Secret** when it is kept as one. **Save to environment** beside it puts the value in the file of the collection or folder. A secret stays out of that file.
- **Bulk edit** in **Vars** shows one variable on each line, as `name: value`. A line that starts with `#` is turned off. A secret shows as `***`, and it keeps its value unless you type over it.
- The name of a folder in **Settings** follows the rules of the sidebar: it cannot be empty or the same as a folder beside it.
- The paths and passphrases of client certificates stay on this computer.

## Cookies

Pirap saves the cookies that servers send and sends them back to the same hosts. Every collection in the workspace shares them, and they stay out of git.

Select **Cookies** at the bottom of the window to see them by domain. You can add, edit and delete cookies there. **Undo** brings back each deletion, one at a time, until you close the window. To send a request without them, turn off **Use saved cookies** in its Settings tab.

## Dev Tools

Press <kbd>⌥</kbd><kbd>⌘</kbd><kbd>I</kbd>, or select **Dev Tools** at the bottom of the window.

- **Console** shows what your scripts print with `console.log`. You can go from a message to its line when the script is in the request itself, not in its folder or collection.
- **Network** lists the last 1,000 requests: the ones you send, and those from scripts, for OAuth 2.0 tokens and for GraphQL schemas. Package downloads are not in it. The details show the headers and the time of each part.
- **Performance** shows the CPU and memory that Pirap itself uses.

Secrets show as `***`. The lists are only in memory, so they are gone when you quit.

<Shot name="dev-network" alt="The Network tab of Dev Tools under a request: five requests with their method, URL, status, what started them, time and size" caption="The Network tab of Dev Tools, with sample data." />

## Common questions

<Faq />
