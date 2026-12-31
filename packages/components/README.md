# components

The building blocks of the screens. A component knows nothing about the use cases of Pirap: it uses `domain`, `icons`, `themes` and `text`, and tells what the user did through a callback or an event.

- Each component has its own folder, `src/<component>/mod.rs`, and is exported from `src/lib.rs`.
- `src/utilities/` holds helpers that are not components by themselves: the focus ring, the place of a popup, styled words, and keys that scroll or follow a list.
- Something that needs `application`, a `Command` or the app's `Menu` goes to `ui/src/shared` or to its screen.
