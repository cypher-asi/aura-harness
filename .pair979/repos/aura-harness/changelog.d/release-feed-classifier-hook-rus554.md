### Release feed: every landing on main is classified by a model and stored

##### Added

- Each change the merge queue lands on `main` is now read from git (its commits, the changelog fragment it added and a summary of its diff) and classified by a cheap model (Claude Haiku when you have it, else the chat-title model; `AURA_RELEASE_FEED_MODEL` picks another) into the release feed the Dev app's Features page reads: its kind, a title and summary a user can read, and the area it touches, with its PR, merge commit, branch, author and landing time.
- Classifying never holds up or fails a landing. When the model fails, times out (45 s) or answers something invalid, a record made from the changelog fragment is stored at once and the model is asked again after 10 minutes, 1 hour, 6 hours, then daily, up to 10 tries. Each merge commit is recorded once.
- So the feed isn't empty on day one, `main`'s history (up to 2000 commits) is backfilled when the app starts, and landings made while it was closed are picked up; the backfilled records are classified about ten every two minutes. `AURA_RELEASE_FEED=0` turns the feed off. See `docs/release-feed.md`.
