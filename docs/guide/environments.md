---
title: Environments
description: An environment is a named set of variables. Pirap imports them from .env, .envrc, Cargo, Docker Compose, Postman, Insomnia, Bruno, JSON and YAML.
planned: 1
faq:
  - q: Does importing .envrc run its commands?
    a: No. Pirap only reads plain assignments. It never runs a command found in a file.
  - q: What happens when the .env file changes after an import?
    a: Pirap remembers the source file and shows a badge. You compare the two and choose which values to take.
  - q: Which value wins when a variable is set in several places?
    a: A value a script sets for one run comes first, then the environment, the flow, the folder, the collection and last the global value. At each level, a local value on this computer comes before the value in the YAML file.
---

# Environments

An environment is a named set of variables, such as `dev` or `staging`. One is active at a time, and requests use its values wherever they contain <code v-pre>{{name}}</code>.

<Shot name="environment" alt="The Environment screen: variables with values, types and secret labels" caption="Design draft of the Environment screen." />

## See the current value

Point at a variable in any field to see its value in the active environment and where it comes from. A variable with no value is shown in red. Secret values stay hidden until you select the eye button.

## Import variables

| Source | What Pirap reads |
| --- | --- |
| `.env` files, any name | Every variable |
| `.envrc` | Plain assignments |
| `.cargo/config.toml` | The `[env]` table, with relative paths resolved |
| Docker Compose | The `environment` values |
| Postman, Insomnia, Bruno | Their environments, from phase 3 |
| JSON and YAML | Keys and values |

<Shot name="env-import" alt="The import window with a list of variables found in a file and the ones that look secret already labelled" caption="Design draft of the variable import." />

Values that look like credentials are labelled as [secret](./secrets) before they are saved. You can change the label in the import window.

## Export variables

Export to `.env` or JSON, and to Postman from phase 3. If the environment has secrets, Pirap asks whether to include them.

## Save your changes

An edited environment is a draft until you select **Save**, as with a request. If a value looks like a credential and has no secret label, Pirap [asks before it saves](./secrets#when-you-save-a-credential).

## Local values

When a script sets a variable, the value goes to a `*.local` file on this computer. It reaches the YAML file, and so git, only when you save it to the environment.

## Common questions

<Faq />
