# components

The building blocks of the screens. A component knows nothing about the use cases of Pirap: it uses `domain`, `icons`, `themes` and `text`, and tells what the user did through a callback or an event.

- Each component has its own folder, `src/<component>/mod.rs`, and is exported from `src/lib.rs`.
- `src/utilities/` holds helpers that are not components by themselves: the focus ring, the place of a popup, styled words, and keys that scroll or follow a list.
- `ModalFocus::open` tells every `when_a_modal_opens`. A view with a menu or a drag of its own ends it there, so a new modal needs no list of them.
- Something that needs `application`, a `Command` or the app's `Menu` goes to `ui/src/shared` or to its screen.
- `cargo run -p pirap-components --example gallery -- <folder> <states|all> <width>` draws components off screen in both themes.

## Fields with variables

- `VariableField` draws a `VariableText`. The caller tells which names have a value with `KnownNames`. Without it no variable counts as missing.
- `VariableEvent::Pointed` and `Reached` tell the variable under the mouse and at the caret, with its bounds in the window, and `None` when it is left. `Entered` is the down arrow on a variable. The card for a variable belongs to the caller.
- Backspace takes a Thai letter with its marks, because the editor of gpui-kit moves by what the reader sees as one letter.

## Tables of keys and values

- `KeyValue::origin` is the place of a row in the list last given to `new` or `set_rows`. Use it to keep what the table does not show, such as fields of a newer Pirap. A new row has none.
- `rows` answers in the table and in the text form, and leaves out rows in which everything is empty.
- In the text form a key with `:` or `//`, and a key or value with a line break or outer spaces, is written in quotes as JSON does.
- `AttachmentAsked` waits for `set_attached`. The table opens no file.

## Two panes

- `SplitPanes` draws two panes over a `Split`, which keeps one share for side by side and one for a stack. `stacked_under` names the width under which the first pane goes on top. It is the width of the place, not of the window.
- `SplitEvent::Moved` comes once when the mouse lets go, and for each press of a key.

## Code

- `CodeEditor` draws a `CodeText`. Use `CodeText::without_variables` for an answer or a script, where `{{name}}` has no meaning.
- An edit clears the marked line and the problems, because they told of the text before it. Set them again on `CodeEvent::Changed`.
- A text over 1 MB is not wrapped: measuring every line of 10 MB holds a frame for far more than 100 ms. `can_wrap` tells whether to offer the switch.
- Find does not mark more than 20,000 results on one line, because the kit lays out each of them in every frame. The find bar asks for more letters.
- `suggest` takes what to offer from the caller. The editor knows no names.
- Tab indents. Esc and then Tab leaves the editor.
- `pirap-themes` gives GraphQL its colours and tells a JSON key from a property of JavaScript, because gpui-kit does neither.

## Markdown

- `MarkdownView` never loads a picture, from the internet or from a file. It draws a frame in its place. HTML in the text shows as it was typed.
- `on_link` hears only `http`, `https` and `mailto` addresses. Other links are drawn as plain text.
