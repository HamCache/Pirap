---
title: When a request fails
description: What Pirap's messages mean when a request is not sent or gets no response, and what to change. Each message names the cause, and most have a button that opens the place to fix it.
planned: 2
faq:
  - q: Did the server get my request when I see no response?
    a: It may have. After a timeout, a lost connection or Stop, the server can have received the request. Check before you send a POST again.
  - q: Is a 404 or a 500 a failed request?
    a: No. The server answered, so you see its response with the status, headers and body. This page is about requests that got no response.
  - q: Where can I see what was sent?
    a: In the Network tab of Dev Tools, until you quit. The Request tab of History keeps each request with the reason it failed.
---

# When a request fails

When a request cannot be sent or gets no response, the response area says why. Most messages have a button that opens the tab, the environment or the line to correct.

## The request was not sent

Pirap did not send your request in these cases. A pre-request script may already have sent its own requests with `pm.sendRequest`.

| Message | What to do |
| --- | --- |
| **3 values are missing** | Fill in the values in the list. A secret can have no value on this computer because [secrets are not in git](./secrets). |
| **This URL can't be used** | Check the URL. It looks like `http://localhost:3000/orders`. |
| **The method … can't be used** | Choose another method. |
| **The header … can't be sent** | Its name or value has a character that HTTP does not allow. |
| **There is no token to send** | Get a token in the **Auth** tab. |
| **The credentials can't be used** | Read the reason and correct the **Auth** tab. |
| **The proxy has no usable address** | Correct the proxy in the **Settings** tab. |
| **Nobody chose … on this computer** | Choose the file again. Pirap sends a file only after you chose it on this computer. |
| **Can't read …** | Check that the file is there, or choose another one. |
| **The files for … are not on this computer** | Choose the client certificate of that host again. |
| **The GraphQL variables are not a JSON object** | Correct the variables in the **Query** tab. |
| **The values fill each other without an end** | Look for variables that use each other in a loop. |
| **The script of … stopped at line …**, or **The script of … stopped the request** | Read the error. For a script of the request itself, a button goes to the line. For the script of a folder or a collection, open that folder or collection. |
| **The script of … skipped the request** | The script called `pm.execution.skipRequest()`. |
| **Add a version to …**, **… was not found** and other messages about a package | Read what to change in the script. See [Packages](./scripts#packages). |
| **The request was not sent** | You chose **Don't send** when Pirap asked about a [secret and a new host](./requests#the-question-before-a-secret-goes-to-a-new-host), or you did not let a script use the [vault](./scripts#vault). |

## No response came

| Message | What to do |
| --- | --- |
| **Can't find …** | Check the spelling of the host and your connection. |
| **Can't connect to …** | Check that the server is running and that the URL is right. If the server refused the connection and the URL starts with a variable, the message also names the variable and the active environment. |
| **No response within …** | Raise the timeout in the **Settings** tab, or set it to 0 to wait without a limit. |
| **Stopped** | You stopped the request. The server may have received it. Check before you send it again. |
| **The server closed the connection** | The server may have received the request. Check before you send it again. |
| **The response is not valid HTTP** | A program that is not an HTTP server may be listening at that address. |
| **The proxy refused** | Read the reason, and check the address, user name and password of the proxy. |
| **More than 10 redirects** | Raise the limit in the **Settings** tab, or check where the server sends you. |
| **The redirect to … was not followed** | The redirect would send a private body to another host. To allow this, turn on **Send Authorization to other hosts** in the **Settings** tab. |

## Certificates

| Message | What to do |
| --- | --- |
| **The server's certificate is not trusted** | For a test server, you can turn off the certificate check in the **Settings** tab of the request. Pirap shows a warning while it is off. |
| **No secure connection** | Check the TLS versions and the cipher suites in the **Settings** tab. TLS 1.0 and 1.1 are off at first. |
| **The client certificate can't be used** | Check the file and its passphrase. |

## Common questions

<Faq />
