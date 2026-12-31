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
- `REQUEST_CONTEXT` holds the keys that work only in this menu, such as ⌃⇥ for the next tab. ⌘W closes the tab first, and the window when no tab is open.

## Git and leaving

- In the UI, `screens/git/desk/mod.rs` makes these calls. It does one write at a time, in the order of the presses, and checks the branch again before a commit. `GitRuns` in `desk/running.rs` knows every write of this run, also of a workspace that is no longer on screen, so that `Desk::finish` can stop them and wait up to 60 seconds for git and its hooks to end.
- `screens/leaving/desk.rs` asks in this order before the window closes: drafts, a running commit, typed commit messages. `leave_after_the_commit` closes the window only when the commit ended as the user expected.
- A test that needs a hook to run while the window goes on uses `WorkInBackground` in `ui/tests/common/mod.rs`. `e2e/tests/git_menu.rs` drives the window against a real repository.
