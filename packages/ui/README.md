# ui

The adapter for the screen: the window, the frame around it, and every screen.

| Folder in `src` | Holds |
| --- | --- |
| `shell/` | The frame: left rail, top bar and Footer |
| `screens/<screen>/` | One screen: what it draws, its `model`, its `desk` and its draft `states` |
| `shared/` | What several screens use, such as `Command`, `Menu` and the git graph |
| `desk/` | What controls the whole window: sessions, running git work, and what the user looks at |
| `dev/` | The list of draft states and the helpers they share |
| `perf/` | The rows of the performance gate that need the window |

A screen draws its `model` and sends a `Command`. `Desk` obeys the command, calls `application`, and gives the screen its next model. The part of `Desk` that serves one screen is in the `desk` of that screen.

## Requests

- `screens/request/` is the first menu of a workspace. `desk/mod.rs` builds its model from the session after every command and every notice, so the screen holds no copy of a request, only what is being typed.
- A request that is on screen comes with its `EditPlace`. Every change goes back through it, so an edit that ends after a branch switch lands on the branch it was typed on.
- `sections/<tab>.rs` is one tab of the request and implements `Tab`: `mark` for the number or the dot on the tab, `new` when it is first shown, `follow` after every new model, and `draw`. A tab keeps only what is being typed, and reads the rest from `shown.page`.
- `answer/<part>.rs` is one tab of the answer and implements `Part`. A new answer makes new parts. `answer/waiting.rs` draws what is there before an answer: nothing sent, sending, stopped, failed. `answer/visualize.rs` draws the page of a script, and opens it from `RequestScreen::set`, never while painting.
- `answer/body/svg/` draws an SVG answer to a PNG. It opens no file that the SVG names and draws no SVG inside another. `work.rs` counts what the drawing costs: a costly picture is drawn less sharp, and too much of it ends as "This picture cannot be drawn".
- `Backend.draw_svg` decides where that happens: `packages/pirap` gives a process of its own with a limit on time and memory, the tests and the draft states call `draw_svg` in their own process. Nothing counts what reading an SVG costs, so the app never calls it directly.
- `inputs/` binds a control to a field of the request, so that a tab writes no event code. `TextBox` is a line with variables, `CodeBox` an editor, `EntryTable` a table of `HeaderEntry`, and `shown.secrets.field` a secret. Each takes a `read` and a `write`: `write` answers the `RequestChange`, or `None` for a text that is no value yet, which `is_wrong` tells.
- `screen.change(RequestChange)` edits the request on screen. `screen.send(RequestCommand)` asks for anything else, and `desk/` obeys it.
- `Page` tells only whether a secret field is filled, not its value. `shown.secrets` asks `desk/secrets.rs` for it when the user opens it, and drops it when the field, the tab or the menu is left.
- `Backend.pages` opens the page of a script: `packages/pirap` gives the locked web view, a test gives `FakePages`.
- `desk/sending.rs` runs what waits for a server, a send or a new token, on a thread of its own. It keeps the state for each branch and request, so an answer of another branch stays there. `Reply` is that state: `page.reply` for the send and `page.token` for the token.
- `states/<tab>.rs` holds the draft states of the tab with the same name. Add their names to `dev/states.rs`.
- `REQUEST_CONTEXT` holds the keys that work only in this menu, such as ⌃⇥ for the next tab. ⌘W closes the tab first, and the window when no tab is open.

## Git and leaving

- In the UI, `screens/git/desk/mod.rs` makes these calls. It does one write at a time, in the order of the presses, and checks the branch again before a commit. `GitRuns` in `desk/running.rs` knows every write of this run, also of a workspace that is no longer on screen, so that `Desk::finish` can stop them and wait up to 60 seconds for git and its hooks to end.
- `screens/leaving/desk.rs` asks in this order before the window closes: drafts, a running commit, typed commit messages. `leave_after_the_commit` closes the window only when the commit ended as the user expected.
- A test that needs a hook to run while the window goes on uses `WorkInBackground` in `ui/tests/common/mod.rs`. `e2e/tests/git_menu.rs` drives the window against a real repository.
