---
name: 'Dev app: the release feed (Features)'
overview: Add a fourth app, Dev, to the dock just left of Settings, with a code icon. Its one area, Features, shows the release feed newest first. Each entry shows its kind tag, title, summary, date, PR and merge commit, drawn with zui in the terminal UI and therefore in the desktop app too.
created_at: 2026-12-06T03:48:12Z
author: f215effe00e38a1a95336538c997f3fff399ed29da4740781d9e5d47ff47b347
model: claude/claude-opus-5-5
machine: aura-rus568-f215
todos:
- id: start
  content: git_start_task, pull main, check whether q1262 has landed
  status: pending
- id: icon-dock
  content: Add Icon::Code and ShellApp::Dev left of Settings; dock sized by ShellApp::COUNT
  status: pending
- id: dev-shell
  content: Dev screen with Features area, Alt+Shift+D, /dev, help text, module docs
  status: pending
- id: widget
  content: aura-ui-widgets release_feed zui component (entries, tags, empty/loading/error) with tests
  status: pending
- id: merge-api
  content: Merge origin/main once q1262 lands (blocker post if not)
  status: pending
- id: feed-state
  content: 'app/dev feed state: request, page/changed/failed handling, ordering, kind tags, keys, mouse'
  status: pending
- id: render
  content: 'renderer/shell/features.rs: lay out and paint the feed through zui, record entry spots'
  status: pending
- id: tests-goldens
  content: Terminal and desktop tests; record new goldens, re-record dock-lane goldens after diff review
  status: pending
- id: docs
  content: design-system.md, release-feed.md status, changelog.d entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, crate tests, check_file_size.sh, git_ship
  status: pending
---

# Dev app: the release feed (Features)

Add a fourth app, Dev, to the dock just left of Settings, with a code icon. Its one area, Features, shows the release feed newest first. Each entry shows its kind tag, title, summary, date, PR and merge commit, drawn with zui in the terminal UI and therefore in the desktop app too.

## Todos

- [ ] git_start_task, pull main, check whether q1262 has landed
- [ ] Add Icon::Code and ShellApp::Dev left of Settings; dock sized by ShellApp::COUNT
- [ ] Dev screen with Features area, Alt+Shift+D, /dev, help text, module docs
- [ ] aura-ui-widgets release_feed zui component (entries, tags, empty/loading/error) with tests
- [ ] Merge origin/main once q1262 lands (blocker post if not)
- [ ] app/dev feed state: request, page/changed/failed handling, ordering, kind tags, keys, mouse
- [ ] renderer/shell/features.rs: lay out and paint the feed through zui, record entry spots
- [ ] Terminal and desktop tests; record new goldens, re-record dock-lane goldens after diff review
- [ ] design-system.md, release-feed.md status, changelog.d entry
- [ ] fmt, clippy -D warnings, crate tests, check_file_size.sh, git_ship

<!-- end of generated header: edit below -->

## How the shell works today

The "apps bar" is the dock in the footer lane under the left panel. Its code is `aura-ui-terminal` `app/shell/` and `renderer/shell/dock.rs`. It holds three `ShellApp`s, Home, Profile and Settings, each a `Button::square` icon. Profile and Settings list their areas in the left panel and draw the picked area's page in the main panel (`renderer/shell/mod.rs`, `render_shell_screen`). The desktop does not draw the dock or these pages itself. It paints the terminal's cell grid and stamps icons from their private-use codepoints, so anything built in the terminal UI also appears in the window. Desktop tests reach it through `tui.dock_chrome()` and `stage.shell.text()`.

zui is the rule: `surface/aura-desktop/tests/it/zui_only` fails on any UI file that writes cells or quads itself. The model to follow is the Integrations page (`renderer/integration_page.rs`). It builds a zui node tree, lays it out with `renderer/zui_form.rs::lay_out` (one cell per unit) and paints it with `paint_body`, which goes through `aura_ui_widgets::zui_look::cells`. App-side rules are added on top of the kit's with `zui::Theme::extend`, as the desktop's own components do. zui doesn't wrap text, so the host wraps the summary to the width it has before building the nodes.

## The read API is not in main yet

RUS554's read API is on `aura/release-feed-classifier-hook-rus554`, which is q1262 and not yet in `origin/main`. It provides:

- `UiEvent::ReleaseFeed(ReleaseFeedRequest::Page(ReleaseFeedQuery))` to ask for a page.
- `UiCommand::ReleaseFeed(ReleaseFeedUpdate::{Page{query,page}, Changed(Box<ReleaseRecord>), Failed{query,message}})` for the answers.
- The data types in `aura_core_types::release_feed`: `ReleaseKind` (Feature, Fix, Perf, Refactor, Docs, Tests, Chore), `ReleaseRecord` and `FeedCursor`.

That branch also adds a no-op `UiCommand::ReleaseFeed(_) => {}` arm in `app/commands/mod.rs` for this page to fill in. Its branch will not be merged into mine.

The work is ordered so that everything not tied to the API comes first: the icon, the dock entry, the Dev shell, and the zui feed component with its own view model. Only then is `origin/main` fetched again. Once q1262 has landed, main is merged and the data wiring is built on it. If it still hasn't landed after the first phase, I'll post a blocker in the channel, keep fetching between the other steps, and not ship until it lands. Shipping a Features page with no data would not meet "done".

## Phase 1: icon, dock and Dev shell

- In `aura-ui/src/icon/mod.rs`, append `Icon::Code`, Carbon `code` (`</>`), to the end of `Icon::ALL` at codepoint `U+10F030`. Its fallback is `{}`, which is two columns, so `hosted` is the codepoint plus a space. Add its path data in `carbon.rs` and a test next to the back-arrow test.
- In `app/shell/mod.rs`, add `ShellApp::Dev`. `ALL` becomes `[Home, Profile, Dev, Settings]`, the label is `DEV`, the icon is `Icon::Code` and the key is `d` (Alt+Shift+D is free). Add a `COUNT` const and use it for `ShellAreas::dock`, `set_dock_areas` and the renderer's `cells`, which are hard-coded to 3 today. `ShellState` gains a `dev: Screen`, used by `shell_screen` and `shell_screen_mut`.
- In `app/shell/page.rs`, `shell_area_names` gives `app/dev::AREAS` (`["Features"]`) for Dev. `shell_page_rows` gives none for Dev, because the Features page is not `PageRow`s.
- Add `/dev` in `app/slash/panels.rs` and `slash_menu.rs`. Change the `help_text.rs` line to `Alt+Shift+H / P / D / S` with "Home, Profile, Dev, Settings". Update the module docs of `app/shell` and `renderer/shell` to name Dev.

## Phase 2: the zui feed component

Add `aura-ui-widgets/src/components/release_feed/`, laid out like a zui-kit folder: `mod.rs`, `view.rs`, `style.rs` and `tests.rs`. Its view model doesn't depend on the read API:

```rust
pub struct FeedEntry { tag: &'static str, tone: TagTone, title: String,
    summary: Vec<String>, date: String, pr: Option<u64>, commit: String, area: String }
pub enum TagTone { Accent, Error, Warning, Muted }
pub enum FeedBody { Loading, Empty, Failed(String), Entries { entries: Vec<FeedEntry>, picked: Option<usize>, more: FeedMore } }
```

Each entry's node is keyed by its index so the host can find its bounds. Its rows are:

- the tag, the title (bold, cut with `…`) and the date at the right end;
- the summary lines under the title;
- a muted meta line, `PR #123 · a1b2c3d · chat`.

The tag is a `release-tag` node with a variant per tone and a fixed width (the widest label plus padding), so the titles line up. The picked entry takes the list row's selection fill, and the pointer's entry takes its hover fill. The empty, loading and failed bodies are single muted lines; failed uses the error colour and says to press `r` to try again. The style rules use only zui tokens (`COLOR_ACCENT`, `COLOR_ERROR`, `COLOR_WARNING`, `COLOR_TEXT_MUTED`, `COLOR_SURFACE`, `SPACE_S`, `TYPE_LABEL`). `wrap_summary(text, width)` reuses `components/info/text.rs::wrap`.

## Phase 3: data wiring, after q1262 lands

Merge `origin/main` once q1262 is in. Then add `aura-ui-terminal/src/app/dev/` with `mod.rs`, `feed.rs` and `tests.rs`:

- `ReleaseFeedState` holds a status (Idle, Loading, Loaded or Failed), records newest first, `next: Option<FeedCursor>`, the `pending` query, the picked entry and the scroll.
- Coming to Dev › Features, by the dock, a key, `/dev` or picking the area, sends `ReleaseFeedRequest::Page(ReleaseFeedQuery::newest(None))` through `link.event_tx` when the state is Idle or Failed. That sets Loading.
- `release_feed_update` replaces RUS554's no-op arm:
  - A `Page` that matches `pending` replaces the records for the first page, or appends them for a `before` page.
  - `Changed` puts the record in its place by `(landed_ms, merge_commit)` in descending order, or replaces the record with the same commit. It is dropped when it is older than the last loaded record while more pages remain.
  - `Failed` sets Failed, or keeps the records and shows an error line when it was a later page.
- A kind maps to its tag as follows: Feature is `feature` (Accent), Fix is `bug fix` (Error), Perf is `perf` (Warning), and Refactor, Docs, Tests and Chore keep their own labels (Muted). Dates are UTC `%b %-d, %Y` (`Jun 15, 2025`), with the year always shown so goldens stay stable. The commit is shortened to 7 characters.
- Keys in the page: Up/Down or `j`/`k` pick an entry, Home and End jump, Enter copies the full merge commit through `select.copy_pending_text`, and `r` reloads. Esc or Tab go back to the list. When the picked entry is within 5 of the end and `next` is set, the next page is requested. In the shell mouse code, a click on an entry picks it, and the wheel over the main panel moves the pick.

## Phase 4: drawing the page

Add `renderer/shell/features.rs`. When Dev is in front, `render_page_panel` calls it instead of the `PageRow` list. It titles the panel `Features` with `titled_panel` and builds the `FeedBody` from the app's state, wrapping summaries at the body's width. It lays the tree out with `zui_form::lay_out` under `zui_look::theme(theme).extend(..., release_feed::rules())`, scrolled so the picked entry shows, and paints it with `paint_body`. Each drawn entry's bounds go into `ShellAreas::page` for the pointer. No new file writes cells directly.

## Tests and goldens

- **Order:** a table-driven test for `Changed` placement (newest, middle, oldest, same commit replaced, older than a partial load dropped). Also tests that a later page is appended, a stale page is ignored, a failed first page shows Failed, and coming back after a failure asks again.
- **Kind tags:** a table over `ReleaseKind::ALL` giving the label and tone, plus widget tests that each tone gives its `release-tag` variant and that tags share one width.
- **Apps bar:** the shell tests check that `ShellApp::ALL` puts Dev right before Settings, plus Alt+Shift+D, `/dev` and cycling. The renderer's dock tests check that there are four cells and that Dev's cell is the one left of Settings's. The desktop's `shell/tests/dock.rs` checks four `dock_chrome` cells and that Alt+Shift+D shows Features, then a feed's titles after `UiCommand::ReleaseFeed`. Its `shell/pointer/tests/dock.rs` checks that a click on Dev's cell brings Dev to the front.
- **Goldens:** a new `renderer/tests/dev_features.rs` records cell goldens with `golden_tests::check_in("lists", …)` for loading, empty, failed and a feed of mixed kinds with one entry picked. The existing goldens that show the dock lane are re-recorded with `AURA_UPDATE_GOLDENS=1`, and `git diff` is checked to confirm only the footer lane changed. Desktop pixel goldens are re-blessed with `AURA_DESKTOP_BLESS=1` only where the dock icon shows, again after checking the diff.

## Docs, checks and shipping

- In `docs/design-system.md`, document the **Release feed** component and its tag (tones, fixed width, rows) and the Dev app in the Settings, Home and Profile section.
- Once it is in main, mark the Features page as built in `docs/release-feed.md`.
- Add `repos/aura-harness/changelog.d/<branch>.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop` and `bash scripts/check_file_size.sh`. Then call `git_ship`.

## Risks

- **Other members' work:** others are working on the dock, and RUS560 is moving menus and modals onto zui. I'll pull main before touching `app/shell/` and `renderer/shell/`, and again before shipping.
- **Icon codepoint:** if another branch takes `U+10F030` first, I'll take the next free codepoint.
- **Narrow lanes:** a narrow left panel already leaves out the cells that don't fit, from the right. With four cells, the narrowest lanes drop Settings before Dev. I'm keeping that existing rule rather than changing the lane's layout.
