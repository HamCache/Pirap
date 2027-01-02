---
title: Import and export
description: Pirap is designed to import and export OpenAPI, Postman, Insomnia, Bruno, HAR and cURL, with a report of everything that could not be converted.
planned: 3
faq:
  - q: What happens to parts Pirap cannot convert?
    a: They are listed in a report after every import and export, so you know what is missing.
  - q: What happens to passwords in an imported file?
    a: Pirap moves the credentials it finds to *.secret files and lists them in the report.
  - q: Can Pirap import a k6 script?
    a: Not yet. It is planned for version 0.6.0. You will be able to use the script as it is, or convert it to a load plan, with a report of the parts that could not be converted.
---

# Import and export

Pirap reads and writes the common API formats. Each import and export ends with a report of what could not be converted.

Version `0.1.0` already imports and exports [environments](./environments#import-variables), with a Postman environment as one of the export formats.

## Formats

| Format | Import | Export |
| --- | --- | --- |
| OpenAPI | 3.0, 3.1, 3.2 | 3.0, 3.1, 3.2 |
| Swagger | 2.0 | No |
| Postman collection | v2.0, v2.1, v3 | v2.1 |
| Postman environment | Yes | Yes |
| Insomnia | v4, v5 | v5 |
| Bruno and OpenCollection | Yes | Yes |
| HAR | Yes | Yes |
| cURL | Yes, also pasted into the URL field | Yes |

Variables have [other sources](./environments#import-variables), such as `.env` files and Docker Compose. From version 0.6.0 you can [import a k6 script](./load-tests#import-a-script), and [export](./load-tests#export-as-a-k6-script) a request, folder, collection, flow or load plan as one.

## Safe imports

- Pirap reads only the file or URL you choose. A link inside a document to another file or site is not followed.
- A file field that points at a file on your computer is left empty until you choose the file.
- Imported [scripts](./scripts) do not run until you trust them.

## Secrets in an export

When an export would contain secrets, or values that look like credentials, Pirap asks first. If you answer no, the file has none.

## Common questions

<Faq />
