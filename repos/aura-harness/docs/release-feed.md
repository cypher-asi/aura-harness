# Release feed

The Dev app's first page, **Features**, lists every change Aura has
shipped, newest first, each tagged by kind. This document is the data
behind it: how a change that lands on `main` becomes a classified record,
where the records are kept, and how the UI reads them.

Status: **built.**

- The record types are `aura_core_types::release_feed`, the store is
  `aura_store_db::release_feed::ReleaseFeedStore` (the `release_feed`
  column family), and the read API is `UiEvent::ReleaseFeed` and
  `UiCommand::ReleaseFeed`, answered by `aura-app`'s
  `event_loop/release_feed`.
- The classifier is `crates/exec/aura-exec-release-feed`: the hook on a
  queue's events (`follow`), the fallback, the retries (`feed/retry.rs`)
  and the backfill and catch-up worker (`worker`). The hub starts one per
  repo queue beside its live feed (`event_loop/release_feed/hook.rs`),
  asking through `KernelClassifier` (`event_loop/release_feed/classifier.rs`).
  `AURA_RELEASE_FEED=0` turns it off.
- The Postgres backup is `aura-store-shadow`'s `release_feed` store
  (D6): each record, keyed by its merge commit, as table 42.
- The Dev app's Features page is built: `aura-ui-terminal`'s `app/dev`
  holds the pages read (`ReleaseFeedState`: newest first, one record
  per merge commit, live changes in their place) and asks for the next
  page near the end; `renderer/shell/features.rs` draws it with the
  `ReleaseFeed` zui component (`aura-ui-widgets`
  `components/release_feed/`), in the terminal and the desktop app
  (`docs/design-system.md`).

## 1. How a landing becomes a record

```mermaid
flowchart LR
  Q[MergeQueue on the hub] -- "QueueEvent::Finished (merged)" --> F[follow]
  R[Cloud queue runner] -. mirrored landing .-> Q
  F --> I[read the landing from git]
  I --> C{LLM classify, 45 s}
  C -- valid answer --> S[(release_feed CF)]
  C -- error, timeout, invalid --> FB[fallback from the changelog fragment] --> S
  W[worker, every 2 min] -- due fallbacks --> C
  B[backfill of main's history] --> FB
  S -- ReleaseFeedUpdate::Changed --> UI[Dev app: Features]
  UI -- "ReleaseFeedRequest::Page(query)" --> S
```

### Where the hook runs: the hub

The hook runs in the hub app (`aura-app`), not on the cloud queue runner.

- The hub hears every landing. A landing the hub makes itself is
  announced by its processor; one the runner makes reaches the hub's
  `MergeQueue` through the mirror (`processor/import.rs`) or
  `settle_landed_runs`. Both end in `QueueEvent::Finished` with the
  entry's merge commit, which the hub's `QueueService` already listens to.
- The hub holds the user's model sign-ins, and every model call goes
  through a kernel so it is recorded (`KernelModelGateway`).
- The hub owns the database the desktop app and terminal UI read.

Landings made while the hub is closed are found when it starts again: a
catch-up scan of the newest 50 commits of the target runs at start, on
each worker pass, and after the event channel lagged.

### Inputs

The queue writes a PR's title and body from the branch's commit subjects
(`integrate/pull_request.rs::pr_text`), so git holds the same text and
no GitHub call is needed. For a landing, the classifier reads:

- the branch, the PR number and the queue entry (`q1238`);
- the PR title (the first commit subject) and body (every subject);
- the commit message bodies;
- each changelog fragment the landing added (`*/changelog.d/*.md` but the
  README);
- `git diff --stat` of the merge against its first parent.

Each part is cut to a few thousand characters. A commit missing locally is
fetched first.

### Model and prompt

The model is the first Claude Haiku among the user's routes, else the
cheap model that writes chat titles (`summary_model(candidates,
title_model(classifier))`, as channel post summaries choose). The
environment variable `AURA_RELEASE_FEED_MODEL` overrides it. Calls are
asked through a kernel the hub opens for a service agent of its own (its
id is the blake3 hash of `aura:release-feed`). No session ever opens that
agent, so it keeps one writer, and every call is in its record. Requests
are auxiliary: no tools, no thinking.

The system prompt (`aura-context-prompts`, `auxiliary/release_note.rs`):

```text
You write the release notes of Aura, an app where AI agents build
software. You are given one change that just landed on the main branch:
its branch, PR title and body, commit messages, changelog fragments and a
summary of the files it changed.

Classify it as exactly one kind:
- feature: something new the user can do, or a visible change to what
  they could do
- fix: something that was broken works now
- perf: the same behavior, faster or lighter
- refactor: code reorganized with no change the user sees
- docs: documentation only
- tests: tests only
- chore: build, CI, dependencies, releases and other upkeep

Write for a user of Aura, not for its developers: say what they can see
or do now, not which files or functions changed.

Answer with exactly one JSON object and nothing else:
{"kind": "...", "title": "...", "summary": "...", "area": "..."}
- title: at most 80 characters, no trailing period
- summary: one or two sentences, at most 400 characters
- area: the app or part it touches, in one to three lowercase words
  (chat, channels, merge queue, desktop, terminal, workflows, cloud, ...)
```

The user prompt lists the inputs above under their own headings.

### Validating the answer

The first JSON object in the reply is read, also inside a code fence. The
kind must be one of the seven (common other names such as `feat` or
`bugfix` are accepted); the title must be 1 to 80 characters, the summary
1 to 400 and the area 1 to 40. Anything else is an invalid answer.

## 2. Reliability

Classification never blocks or fails a landing.

- The hook handles each landing in a task of its own, after the queue
  announced it; the queue never waits for it.
- **Timeouts:** a model call may take 45 s; each git command 20 s, and the
  fetch of a missing commit 60 s.
- **Fallback:** when the model fails, times out or answers something
  invalid, a fallback record is stored at once, made from the changelog
  fragment the landing added:
  - its title is the fragment's `###` heading;
  - its summary is the fragment's first bullet, cut to two sentences;
  - its kind follows the fragment's first `#####` heading: Added and
    Changed give `feature`, Fixed and Security give `fix`, Removed gives
    `chore`.

  Without a fragment, the kind comes from the commit subject's
  conventional prefix (`fix:`, `docs:`), then keywords in the branch name
  (`fix`, `docs`, `test`, `refactor`, `perf`), then whether only docs or
  only tests changed, and is otherwise `chore`. Every fallback is marked
  for reclassification (`Classification::Fallback`, with `reclassify`
  set).
- **Retries:** a fallback is asked about again after 10 minutes, then
  1 hour, 6 hours and 24 hours, then every 24 hours, up to 10 attempts;
  after that it is kept as final (`reclassify` cleared). A worker pass
  runs every 2 minutes and classifies at most 10 due records, one at a
  time.
- **Idempotency:** the merge commit is the key. A landing whose commit has
  a record is not stored again (`insert_new`); a record a model wrote is
  never asked about again; a fallback is upgraded in place (`upsert`). An
  in-flight set keeps the hook and the worker from asking about one
  commit twice at once.
- **Logs** carry the commit, the kind, the model, the outcome and
  durations, never prompts, replies or tokens.

## 3. Backfill

So the feed is not empty on day one, the hub backfills the target's
history once it starts. Backfill only inserts records; it makes no model
call. It walks `git log --first-parent` of the target, up to 2000
commits, and skips merges of the target into itself (`Merge branch
'main' ...`, `Merge remote-tracking branch 'origin/main'`). Each other
commit is a landing:

- a queue merge, named by its `Aura-Queue-Entry: qN <branch> <head>`
  trailer;
- a GitHub merge, `Merge pull request #N from owner/branch`;
- or a direct commit.

Each landing without a record gets a fallback record, due now. The retry
worker then classifies them ten at a time, which keeps the cost bounded:
on this repo about 600 Haiku calls, roughly $2.

A queue merge commit names its entry, not its PR, so before it walks git
the hub reads the queue's own history (the queue file and
`merge-history.jsonl`, up to 2000 finished entries) and gives each
merge commit it lists that entry's PR number (`ReleaseFeed::learn`).

**How it runs.** Nobody starts it: the hub runs it each time it opens a
repo's merge queue (at start, or when a channel's project gets one), and
the worker repeats a catch-up of the newest 50 commits every 2 minutes.
To run it again by hand, restart the app. It can't run as a separate
command while the app runs, as only one process may open the database.

**Running it twice is safe.** The merge commit is the key: a landing
that has a record is never stored again and never asked about again. It
only gets the PR, entry, branch or author its record lacks, so a record
backfilled before the queue's history was read gets its PR on the next
run, and a run with nothing new writes nothing.

## 4. Storage

The records are in the hub's RocksDB, the database Aura keeps its data
in, in the `release_feed` column family; values are sealed at rest like
every other content family. Postgres stays a backup only: `aura-store-shadow`'s `release_feed` store
copies each record there (section 6, D6).

### The record

`aura_core_types::release_feed::ReleaseRecord` (times in ms since the Unix
epoch):

| Field | Holds |
|---|---|
| `merge_commit` | The commit that brought it onto the target; the key |
| `landed_ms` | When it landed |
| `repo`, `target` | The repo (its `origin` key, else its folder) and branch (`main`) |
| `kind` | `feature`, `fix`, `perf`, `refactor`, `docs`, `tests` or `chore` |
| `title` | A short title a user can read |
| `summary` | One or two sentences for the user |
| `area` | The app or part it touches |
| `pr`, `branch`, `author`, `entry` | PR number, merged branch, author's agent code (`RUS554`), queue entry (`q1238`), when known |
| `classified` | `{"by": "llm", "model", "at_ms"}` or `{"by": "fallback", "reason"}` |
| `reclassify` | `{"attempts", "due_ms"}` while a model should still be asked |

The author code is the last `-xxx123` segment of the branch, uppercased
(`aura/fix-scroll-rus12` gives `RUS12`).

### Rows

| Key | Value |
|---|---|
| `c/{sha}` | The record, sealed JSON |
| `t/{landed_ms:020}/{sha}` | Empty: every record by time |
| `k/{kind}/{landed_ms:020}/{sha}` | Empty: each kind's records by time |
| `p/{due_ms:020}/{sha}` | Empty: records due for a model, by due time |

A record and its index rows change in one `WriteBatch` under the store's
write lock, so the indexes never disagree with the records; `upsert`
deletes the old index rows in the batch that writes the new.

## 5. The read API

The desktop app and the terminal UI talk to the hub through `aura-ui`'s
events:

- `UiEvent::ReleaseFeed(ReleaseFeedRequest::Page(query))` asks for a page.
  `ReleaseFeedQuery { kind, before, limit }`: `kind` filters by one kind
  (all when `None`), `before` is the cursor of the last record shown (the
  newest when `None`), `limit` defaults to 50 and is at most 200.
- `UiCommand::ReleaseFeed(ReleaseFeedUpdate::Page { query, page })`
  answers it: `page.records` newest first, ordered by `(landed_ms,
  merge_commit)`, and `page.next`, the cursor of the next page, `None` at
  the oldest. Cursors are exclusive, so pages neither repeat nor skip.
- `ReleaseFeedUpdate::Failed { query, message }` answers a request that
  could not be read (no database in this session, a store error).
- `ReleaseFeedUpdate::Changed(record)` is sent live whenever a record is
  stored or changed (phase 2). An open page puts it in its place, or
  replaces the record of its commit.

The hub reads the store on `spawn_blocking` in a task of its own, so a
page request never holds up its event loop.

## 6. Decisions

Each can be changed later.

- **D1. The hook runs in the hub, not the runner** (section 1). The
  runner has no sign-ins and no database the UI reads.
- **D2. Seven kinds:** `feature`, `fix`, `perf`, `refactor`, `docs`,
  `tests`, `chore`. Build, CI, dependency and release changes are `chore`.
- **D3. Haiku first,** else the chat-title model, overridable with
  `AURA_RELEASE_FEED_MODEL`.
- **D4. Fallback from the changelog fragment,** retried with backoff up to
  10 attempts (section 2).
- **D5. Backfill inserts fallbacks only;** the retry worker classifies
  them gradually, bounding the cost.
- **D6. Postgres stays a backup.** `aura-store-shadow`'s `release_feed`
  store copies the family's record rows (`c/{sha}`, the opened record)
  to table 42 (`docs/postgres-stores.md`); the index rows are rebuilt
  from them, so they are not copied. Rows are keyed by merge commit, so
  a pass that runs again writes nothing and a reclassified record
  replaces its row. The app reads the feed from the local store only.
- **D7. Times are milliseconds** since the Unix epoch, as the other
  stores keep them.
- **D8. Every repo the hub's merge queue lands in has a feed.** Records
  carry their `repo`, but a page doesn't filter by it yet: add a `repo`
  field to `ReleaseFeedQuery` when the Dev app shows more than one repo.
- **D9. Backfilled queue merges get their PR from the queue's history,**
  as their merge commit names only the entry. Landings older than the
  history the queue keeps, and direct commits, have none.
- **D10. Git runs as the queue's does**, a declared exception to the
  executor rule: reads only, and fetches of the target into the private
  ref `refs/aura-release-feed/<target>` (`--refmap=`, so it never races
  the queue's fetches for `refs/remotes/origin/*`).
