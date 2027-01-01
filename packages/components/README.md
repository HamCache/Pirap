# components

The building blocks of the screens. A component knows nothing about the use cases of Pirap: it uses `domain`, `icons`, `themes` and `text`, and tells what the user did through a callback or an event.

- Each component has its own folder, `src/<component>/mod.rs`, and is exported from `src/lib.rs`.
- `src/utilities/` holds helpers that are not components by themselves: the focus ring, the place of a popup, styled words, and keys that scroll or follow a list.
- `ModalFocus::open` tells every `when_a_modal_opens`. A view with a menu or a drag of its own ends it there, so a new modal needs no list of them.
- Something that needs `application`, a `Command` or the app's `Menu` goes to `ui/src/shared` or to its screen.
- `cargo run -p pirap-components --example gallery -- <folder> <states|all> <width>` draws components off screen in both themes.

## Fields with variables

- `VariableField` draws a `VariableText`. The caller tells which names have a value with `KnownNames`. Without it no variable counts as missing.
- `VariableEvent::Pointed` and `Reached` tell the variable under the mouse and at the caret, with its bounds in the window, and `None` when it is left. `Entered` is ⌥Return on a variable, or the down arrow in a field of one line. `CodeText` and `KeyValues` tell the same events. The text form of a table tells none.
- A field of one line shows a line break as `␊` or `␍` and a tab as `␉`. `text()`, `rows()`, Copy and Cut give the real characters. `input().value()` and `VariablePlace.range` count in the text that is shown, where each mark takes 3 bytes. A value that holds one of these three signs itself is read back as the character it stands for.
- `KeyValues::rows()` keeps a row that was given empty and leaves out a row that the user emptied. ⌘Z brings back a deleted row or takes away pasted ones, one step, until the next change. Give `rows()` back with the descriptions as often as you like while the text form is open.
- A paste of several lines is read as the text form (`key: value`, `//` turns a row off, `:authority: a` keeps its first colon). When the first cell holds no `key:`, a tab splits the cells of a sheet: the third and later ones go into the description.
- Backspace takes a Thai letter with its marks, because the editor of gpui-kit moves by what the reader sees as one letter.

## The card of a variable

- Keep one `VariableCard` for a page, draw it once as the last child, and call `VariableCard::follow(&card, &text, window, cx)` for each `VariableText`, `CodeText` and `KeyValues` of the page. Hold the subscriptions. `follow` opens, closes and places the card.
- On `CardEvent::Opened(name)` give what is known about the name with `show`. Call `show` again when the files change: text that the user typed stays.
- `SaveAsked` names one place. Answer with `tell(outcome, content)`. When both places were typed in, the second `SaveAsked` comes after the first answer. `UndoAsked` lists what was saved, the last one first. Answer it with `Undone`, or with `CouldNotUndo(side)` for the first place that could not be put back: the card stays open and names that place.
- `CardContent` has no secret value, only that there is one. A box that was typed in before the name turned out to be secret is masked on the next `show`. `RevealAsked` and `CopyAsked` ask for it. Answer with `reveal`, or copy it and `tell` the card `Copied`. A typed value travels as a `SecretValue`, so `Debug` of an event does not show it.
- The mouse opens the card after 250 ms and has 200 ms to reach it. A card with typed text, an error or a question never closes because the mouse left. A click outside saves what was typed.

## Tables of keys and values

- `KeyValue::origin` is the place of a row in the list last given to `new` or `set_rows`. Use it to keep what the table does not show, such as fields of a newer Pirap. A new row has none.
- `rows` answers in the table and in the text form, and leaves out rows in which everything is empty.
- In the text form a key with `:` or `//`, and a key or value with a line break or outer spaces, is written in quotes as JSON does.
- `AttachmentAsked` waits for `set_attached`. The table opens no file.

## Tabs

- `Segments` is a control with a few choices of the same width. `TabRow` is a row of tabs over a page: a tab can show a count or a dot with `TabChoice::mark`, which also takes the words for a screen reader.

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
- The view marks the ends of Thai words in what it draws, so that long Thai breaks between words. Copied text and addresses come without the marks. A text with zero-width spaces of its own is drawn and copied as it is. More than a few hundred new letters are marked in the background.
- `scrolls` makes the view fill its place, draw only the blocks in sight, and scroll with the keys.
- `MarkdownEditor` joins a `CodeText`, a toolbar and a `MarkdownView`. Each button is one undo step, and the focus goes back to the text. ⌘B, ⌘I, ⌘E and ⌘K belong to the editor while its text or toolbar has the focus, and win over the same keys of the app when the app bound its keys first.
- The editor saves nothing. Listen to `MarkdownEvent::Changed` and tell it `set_status`.
- Over 32 KB the result follows 150 ms after the last letter.
- `cargo run --release -p pirap-components --example markdown_typing` measures typing in 200 KB and fails over 16.7 ms.
