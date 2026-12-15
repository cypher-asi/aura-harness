### Release feed: the store and read API behind the Dev app's Features page

##### Added

- A release feed: one record per change that landed on `main`, with its kind (feature, fix, perf, refactor, docs, tests or chore), a title and summary a user can read, the area it touches, and its PR, merge commit, branch, author and landing time. The records are kept in the hub's database (`release_feed`, sealed like the rest), and the desktop app and terminal UI can ask for them newest first, a page at a time, filtered by kind (`UiEvent::ReleaseFeed`, answered by `UiCommand::ReleaseFeed`). Nothing writes records yet: classifying each landing with a model, and backfilling `main`'s history, come next. The design is in `docs/release-feed.md`.
