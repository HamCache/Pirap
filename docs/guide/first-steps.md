---
title: First steps
description: The first session in Pirap, as designed. Open a folder, import an API document, pick an environment, send a request and save it to a file.
planned: true
faq:
  - q: Does the folder have to be a git repository?
    a: No. Pirap works in any folder. Branch features appear when the folder is in a git repository.
  - q: What does Pirap add to my folder?
    a: One folder named pirap, and lines in your .gitignore that keep secrets, local values, history and drafts out of git.
---

# First steps

A first session in Pirap has five steps: open a folder, import a document, pick an environment, send, and save. The app is not released, so read this page as a walk through the design.

## 1. Open a folder

Choose the folder that holds your project. Pirap creates a `pirap/` folder inside it and stores everything there. See [Workspace files](./workspace).

## 2. Import what you have

Select **Import** and give Pirap a file or a URL. An axum app that uses [axum-autodoc](./axum-autodoc) serves its document at `/openapi/json`. Postman, Insomnia, Bruno, HAR and cURL work too. See [Import and export](./import-export).

After an import, a report lists each part that could not be converted.

## 3. Pick an environment

An environment holds the variables your requests use, such as `base_url`. Choose the active one at the top right. If your values are in a `.env` file, [import that file](./environments#import-variables).

## 4. Send

Open a request and select **Send**. The button becomes **Stop** until the response arrives. Point at a <code v-pre>{{variable}}</code> to see its value in the active environment.

<Shot name="variable" alt="A card over the base_url variable that shows its current value and where the value comes from" caption="Design draft: the card that opens when you point at a variable." />

## 5. Save

An edited request is a draft until you select **Save**. Saving writes its YAML file, which you commit with your usual git tool.

## Common questions

<Faq />
