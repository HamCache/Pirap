---
title: Import and export
description: Pirap imports OpenAPI, Swagger, Postman, Insomnia, Bruno, HAR and cURL, shows you everything before it saves, and reports what it could not convert.
planned: 3
faq:
  - q: What happens to parts Pirap cannot convert?
    a: They are listed before you import and in the report afterwards, so you know what is missing.
  - q: What happens to passwords in an imported file?
    a: Pirap moves the credentials it finds to *.secret files and asks you about text in scripts and docs that looks like a secret.
  - q: Do imported scripts run?
    a: Not until you trust them. Pirap asks again when the text of a script changes.
  - q: Can Pirap import a k6 script?
    a: From version 0.6.0. You will be able to use the script as it is, or convert it to a load plan, with a report of the parts that could not be converted.
---

# Import and export

Pirap reads the common API formats. You see what an import will make before Pirap saves anything.

Version `0.1.0` imports and exports [environments](./environments#import-variables), with a Postman environment as one of the export formats.

## Start an import

You can start in four places:

- Choose **Import…** in the **File** menu, or press <kbd>⌘</kbd><kbd>⇧</kbd><kbd>I</kbd>.
- Choose **Import…** in the **New** menu of the side panel.
- Select the import button on the empty collection list.
- Drop a file or a folder on the window.

In the import window, drop a file or a folder, select **Choose…**, or type the address of an OpenAPI document and select **Load**. Pirap finds the format by itself.

Pirap sends no sign-in with an address. It does not follow a redirect to another server.

<Shot name="import-pick" alt="The import window before a file is chosen, with a drop area, a Choose button and a field for the address of an OpenAPI document." caption="Drop a file or a folder, choose one, or load an OpenAPI document from an address. Picture from an earlier prototype." />

## Formats

| Format | Import |
| --- | --- |
| OpenAPI | 3.0, 3.1, 3.2 |
| Swagger | 2.0 |
| Postman collection | v2.0, v2.1, v3 |
| Postman environment and globals | Yes |
| Insomnia | v4, v5 |
| Bruno and OpenCollection | Yes |
| HAR | Yes |
| cURL | A file that holds a cURL command |

Variables have [other sources](./environments#import-variables), such as `.env` files and Docker Compose. From version 0.6.0 you can [import a k6 script](./load-tests#import-a-script).

## Check before you save

Pirap shows the requests, folders, environments and Global variables it will make. **Nothing is saved yet.**

<Shot name="import-ready" alt="The import window with a Postman collection read: a tree of folders and requests with ticks, and a choice of where to put them." caption="A Postman file before the import. Take the ticks off what you do not want. Picture from an earlier prototype." />

- Under **What to bring in**, take the ticks off what you do not want.
- Under **Put it in**, choose a new collection, a folder in this collection, or a folder in this folder.
- Read the list of what is not brought in and what changes on the way in.

<Shot name="import-openapi" alt="The import window with an OpenAPI document read from an address, showing its folders, requests and environments." caption="An OpenAPI document read from an address, before the import. Picture from an earlier prototype." />

## Secrets

Pirap moves the credentials it finds to `*.secret` files, which stay out of git. Text in a script or in docs may only look like a secret, so Pirap asks you. You choose **Move to a secret**, **It is not a secret**, or **Leave it out**. Answer each question before you import.

<Shot name="import-ask" alt="The import window asking about text in a script that looks like a secret, with the value hidden." caption="Pirap asks about a value that looks like a secret before it imports. Picture from an earlier prototype." />

## After the import

A message says what was imported. **Show report** lists what Pirap moved, changed and left out. **Undo** removes what the import made. If you have changed something since the import, Pirap asks before it removes that part.

## Safe imports

- Pirap opens only the file, folder or address you choose. It does not follow a link to a web address.
- A file field that points at a file on your computer stays empty until you choose the file.
- Imported [scripts](./scripts) do not run until you trust them. Read the script in the **Script** tab, then press **Trust this script**. Pirap asks again when its text changes.

## Export and share

Pirap exports these formats, with a report of what could not be converted:

| Format | Export |
| --- | --- |
| OpenAPI | 3.0, 3.1, 3.2 |
| Postman collection | v2.1 |
| Insomnia | v5 |
| Bruno and OpenCollection | Yes |
| HAR | Yes |
| cURL | Yes |

When an export would contain secrets, or values that look like credentials, Pirap asks first. If you answer no, the file has none.

There are also **Share**, **Copy as cURL** and HTML docs of a collection. A cURL command that you paste into the URL field becomes a request.

[Environments](./environments#import-variables) already have their own import and export, with a Postman environment as one of the export formats.

## Common questions

<Faq />
