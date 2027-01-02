---
title: Search and keyboard
description: Find a request or an environment with ⌘K, and use Pirap without a mouse. Every shortcut in one place, with the keys for tabs, trees, tables and code.
faq:
  - q: Can I change the shortcuts?
    a: Only the numbers change. ⌘1 to ⌘8 follow the order you give the menus. All other shortcuts are fixed.
  - q: Does search look inside bodies and headers?
    a: No. It looks at the names and URLs of requests and the names of environments. It never searches or shows a secret value.
  - q: How do I get out of a code box with the keyboard?
    a: Press Esc, then Tab. In a code box, Tab alone types an indent.
---

# Search and keyboard

## Search

Press <kbd>⌘</kbd><kbd>K</kbd> or select the search box at the top. Before you type, it shows what you opened last.

- It finds requests by name and URL, and environments by name. Folders, collections, headers and bodies are not searched.
- When you type several words, each one must match.
- <kbd>↑</kbd> and <kbd>↓</kbd> move through the list, <kbd>↩</kbd> opens the result, and <kbd>esc</kbd> closes the search.
- The list shows at most 50 results.

Search will find mock servers from version `0.4.0`, flows and NFTs from `0.5.0`, and load tests from `0.6.0`.

## The whole app

| Keys | Action |
| --- | --- |
| <kbd>⌘</kbd><kbd>K</kbd> | Search |
| <kbd>⌘</kbd><kbd>1</kbd> to <kbd>⌘</kbd><kbd>8</kbd> | Go to a menu, in the order of the list on the left |
| <kbd>⌘</kbd><kbd>,</kbd> | Settings |
| <kbd>⌘</kbd><kbd>B</kbd> | Show or hide the sidebar |
| <kbd>⌘</kbd><kbd>O</kbd> | Open another folder |
| <kbd>⌘</kbd><kbd>S</kbd> | Save the request, collection, folder or environment on the screen |
| <kbd>⌥</kbd><kbd>⌘</kbd><kbd>I</kbd> | Show or hide the [Dev Tools](./requests#dev-tools) |
| <kbd>⇧</kbd><kbd>⌘</kbd><kbd>W</kbd> | Close the window |
| <kbd>⌘</kbd><kbd>M</kbd> | Minimize the window |
| <kbd>⌘</kbd><kbd>H</kbd> and <kbd>⌥</kbd><kbd>⌘</kbd><kbd>H</kbd> | Hide Pirap, or hide the other apps |
| <kbd>⌘</kbd><kbd>Q</kbd> | Quit |

## Requests and tabs

| Keys | Action |
| --- | --- |
| <kbd>⌘</kbd><kbd>↩</kbd> | Send |
| <kbd>⌘</kbd><kbd>.</kbd> | Stop |
| <kbd>⌘</kbd><kbd>T</kbd> | New request |
| <kbd>⌘</kbd><kbd>W</kbd> | In **Request**, close the tab. With no tab open, or in another menu, close the window |
| <kbd>⌃</kbd><kbd>⇥</kbd> or <kbd>⇧</kbd><kbd>⌘</kbd><kbd>]</kbd> | Next tab |
| <kbd>⌃</kbd><kbd>⇧</kbd><kbd>⇥</kbd> or <kbd>⇧</kbd><kbd>⌘</kbd><kbd>[</kbd> | Previous tab |
| <kbd>←</kbd>, <kbd>→</kbd>, <kbd>Home</kbd> and <kbd>End</kbd> | Move between tabs while a tab has the focus |
| <kbd>⌫</kbd> | Close the tab that has the focus |
| <kbd>↩</kbd> in the tree | Keep the tab of the item you are previewing |

In the [Git menu](./commit), <kbd>⌘</kbd><kbd>↩</kbd> commits what you staged.

## Trees, menus and panes

| Keys | Action |
| --- | --- |
| <kbd>→</kbd> and <kbd>←</kbd> | Open and close a folder in the tree |
| <kbd>⇧</kbd><kbd>F10</kbd> | Open the menu of the item that has the focus |
| <kbd>⌥</kbd><kbd>↑</kbd> and <kbd>⌥</kbd><kbd>↓</kbd> | Move a request, a folder, a collection, a menu or a table row |
| Arrow keys | Change the size of the sidebar or a pane while its edge has the focus |

## Code and text

These work in the body, script and response boxes.

| Keys | Action |
| --- | --- |
| <kbd>⌘</kbd><kbd>F</kbd> | Find |
| <kbd>⌘</kbd><kbd>G</kbd> and <kbd>⇧</kbd><kbd>⌘</kbd><kbd>G</kbd> | Next and previous result |
| <kbd>⌥</kbd><kbd>↩</kbd> | Open the [card of the variable](./requests#see-the-current-value) under the cursor |
| <kbd>esc</kbd>, then <kbd>⇥</kbd> | Leave the code box |

In the editor for [Docs](./requests#docs), <kbd>⌘</kbd><kbd>B</kbd> makes text bold, <kbd>⌘</kbd><kbd>I</kbd> italic and <kbd>⌘</kbd><kbd>E</kbd> code. <kbd>⌘</kbd><kbd>K</kbd> adds a link.

## VoiceOver and motion

Buttons, fields and code boxes have labels that VoiceOver can read. When **Reduce motion** is on in macOS, Pirap leaves out its animations. It reads that setting when it starts, so start Pirap again after you change it.

## Common questions

<Faq />
