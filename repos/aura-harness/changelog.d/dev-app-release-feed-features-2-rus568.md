### The Dev app shows what shipped: the release feed

##### Added

- A Dev app in the dock, just left of Settings, with a code icon
  (Alt+Shift+D, `/dev`). Its first area, Features, lists every change
  that landed, newest first: each entry's kind as a tag (feature, bug
  fix, perf, refactor, docs, tests, chore), its title, summary and
  date, and its PR and short merge commit. It loads older changes as
  you near the end, takes new landings live, and says so while it
  loads, when nothing has landed, and when the feed can't be read
  (`r` asks again). Enter copies an entry's merge commit. The page is a
  zui component (`ReleaseFeed`), so the desktop app and the terminal UI
  draw it the same.
- `Icon::Code`, Carbon's `code`, for the Dev app's dock icon.
