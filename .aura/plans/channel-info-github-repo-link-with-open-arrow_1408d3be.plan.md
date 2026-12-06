---
name: 'Channel INFO: GitHub repo link with open arrow'
overview: Show the channel project's GitHub repo (`owner/name`) as a link row with an arrow button in INFO's PROJECT section; the link and the arrow both open the repo page in the default browser. The slug is read from the project checkout's `origin` remote off the event loop.
created_at: 2026-12-05T20:26:12Z
author: ab4aec7c4965fc85246c471da8d3306b545a4f1b8ac499a6914e270acd28d648
model: claude/claude-opus-5-5
machine: aura-rus482-ab4a
todos:
- id: view-field
  content: Add `github` to `ChannelProjectView` with `github_page()` + tests; fix struct literals
  status: pending
- id: app-read
  content: Add `git_files::github_repo` + tests (HTTPS, SSH, non-GitHub, missing)
  status: pending
- id: app-fill
  content: Add `project_repos::fill`, call it in `send_channels_with` and `show_opening`, with a tokio test
  status: pending
- id: ui-state
  content: Add hover targets, `InfoRepoSpot` state, hover and click handling in INFO
  status: pending
- id: ui-render
  content: Draw the repo link row with the Launch arrow in `channel_info.rs` and record its spots
  status: pending
- id: ui-tests
  content: Add renderer tests in `channel_info_repo.rs` and desktop test `info_repo.rs`
  status: pending
- id: docs
  content: Update STYLEGUIDE INFO entry and add changelog.d entry
  status: pending
- id: gates-ship
  content: Run fmt, clippy, crate tests and check_file_size, then git_ship
  status: pending
---

# Channel INFO: GitHub repo link with open arrow

Show the channel project's GitHub repo (`owner/name`) as a link row with an arrow button in INFO's PROJECT section; the link and the arrow both open the repo page in the default browser. The slug is read from the project checkout's `origin` remote off the event loop.

## Todos

- [ ] Add `github` to `ChannelProjectView` with `github_page()` + tests; fix struct literals
- [ ] Add `git_files::github_repo` + tests (HTTPS, SSH, non-GitHub, missing)
- [ ] Add `project_repos::fill`, call it in `send_channels_with` and `show_opening`, with a tokio test
- [ ] Add hover targets, `InfoRepoSpot` state, hover and click handling in INFO
- [ ] Draw the repo link row with the Launch arrow in `channel_info.rs` and record its spots
- [ ] Add renderer tests in `channel_info_repo.rs` and desktop test `info_repo.rs`
- [ ] Update STYLEGUIDE INFO entry and add changelog.d entry
- [ ] Run fmt, clippy, crate tests and check_file_size, then git_ship

<!-- end of generated header: edit below -->

## How it works today

A channel's INFO tab is drawn by `crates/ui/aura-ui-terminal/src/renderer/channel_info.rs` as list rows. PROJECT shows the project's name and folder (`project_lines`). Its heading has a copy button that copies the folder. The data comes from `ChannelProjectView` (`crates/ui/aura-ui/src/events/views/channels.rs`, which holds `id`, `name` and `folder`). `aura-app` builds that struct in `event_loop/channels/list.rs::project_view`. Nothing in the view knows about the repo.

Most of the pieces already exist:
- `event_loop/channels/git_files.rs` reads a checkout's `origin` URL from git's own files, with no git process. It already turns that URL into `owner/name` with `aura_exec_merge_queue::forge::RepoSlug::from_remote_url`, which handles HTTPS, `git@github.com:o/r` and `ssh://` forms and drops any credentials.
- `Icon::Launch` (Carbon `arrow--up-right`, `↗` in a terminal) is the app's "opens a page outside the app" icon. QUEUE's arrow uses it (`renderer/channel_queue/rows.rs::arrow_end`).
- `App::open_link` (`app/chat_links.rs`) hands a URL to `open_with_system`, which spawns the opener and reaps it on a thread, so it never blocks the UI. Tests can hold links with `hold_opened_links` and read them back with `opened_links`.
- The HOST tab already has a document link that is underlined under the pointer and opened by a click (`renderer/host_links.rs`, `app/host_tab/mod.rs::click_host`). That is the pattern to copy.

## Decisions

- **Where the URL comes from:** the project folder's git `origin` remote, read through `git_files`. The view carries only the validated slug as `github: Option<String>`. The UI builds `https://github.com/owner/name` from it. Only the slug crosses to the UI, so a token inside a remote URL is never shown.
- **Edge cases:** the row is left out when the channel has no project, when the project has no folder (a missing project), when the folder is not in a repo, when the repo has no `origin`, when `origin` is not on GitHub, or when the slug would not make a clean link. We never show the raw remote, so there is no broken link and no leaked credential.
- **Look:** the row sits under the project line, as PROJECT's last detail line. `owner/name` is drawn with `Info::link`: `list_primary` at rest and underlined under the pointer, the same as HOST's links. At the right end is a small icon-only button, `Button::new(ButtonContent::Icon(Icon::Launch), ButtonSize::Small)`, in the same columns as the heading copy buttons above it (`width - ROW_INSET - button.width()`). That way its glyph lines up with the `⧉` icons. It takes the standard button hover. A row too narrow to keep about 8 columns of the name drops the arrow and keeps the link.
- **Clicks:** a click on the link or on the arrow opens the page through `open_link`. Both hover targets count as links, so the desktop shows a hand cursor.

```text
 ▾  PROJECT                           ⧉
    zodeproj  /src/zodeproj
    cypher-asi/aura-harness           ↗
```

## Step 1: The view field (aura-ui)

In `events/views/channels.rs`, add a field to `ChannelProjectView`, marked `#[serde(default, skip_serializing_if = "Option::is_none")]`:

```rust
/// Its repo on GitHub as `owner/name`, from its checkout's `origin` remote
pub github: Option<String>,
```

Add `ChannelProjectView::github_page(&self) -> Option<String>`. It trims the slug and splits it at `/` into exactly two parts. Each part must be non-empty, not `.` or `..`, and made only of ASCII letters, digits and `-_.`. It then returns `https://github.com/{owner}/{name}`. Unit tests:
- `o/r` gives the URL.
- `None`, empty, `o`, `o/`, `o/r/x`, `../r`, `o/r?x` and `o r/x` give `None`.
- A serde round-trip keeps the field, and JSON without it reads as `None`.

Then fix every struct literal of `ChannelProjectView` that has no `..Default::default()`. The compiler will list them: `list.rs` (both arms, `github: None`), `channel_form/mod.rs::listed_choices`, `events/tests.rs`, `channel_form/tests.rs`, `app/tests/support.rs`, `renderer/tests/{channel_info,channels,copy_buttons,copy_buttons_hosted}.rs` and the desktop's `pointer/tests/info_copy.rs`.

## Step 2: Read the slug off the event loop (aura-app)

- In `event_loop/channels/git_files.rs`, add `pub(super) fn github_repo(folder: &Path) -> Option<String>`. It runs `find_git_dir`, then `common_dir`, then `origin_slug`, which already exist. Add table-driven tests using the existing `checkout` helper. HTTPS `https://github.com/o/r.git`, scp-style SSH `git@github.com:o/r.git` and `ssh://git@github.com/o/r` all give `o/r`, as does a subfolder of the checkout. Non-GitHub `https://gitlab.com/o/r.git` gives `None`, so does a checkout with no origin, and so does a folder in no repo.
- Add a new module `event_loop/channels/project_repos.rs` with `pub(crate) async fn fill(summaries: &mut [ChannelSummary])`. It collects each channel whose project has a non-empty folder. It then runs `git_files::github_repo` for all of them in one `tokio::task::spawn_blocking`, as `workspaces::fill` does, and sets `project.github`. A join error is logged with `warn!`, and the summaries are left as they were. Register it in `channels/mod.rs` and re-export it as `pub(crate) use project_repos::fill as fill_project_repos;`. Add a `#[tokio::test]` with a tempdir checkout. A project there gets `o/r`. A project with an empty folder, and a channel without a project, stay as they were.
- Call it in `list.rs::send_channels_with`, next to `workspaces::fill`. Also call it in `session/mod.rs::show_opening` before the first `SetChannels`, so the row shows from the first frame.

## Step 3: Draw the row and record where it is (aura-ui-terminal)

- In `app/hit_targets.rs`, add two `HoverTarget` variants: `ChannelInfoRepoLink` and `ChannelInfoRepoArrow`. Add both to `hover_pane` (as `Pane::Side`) and to `kind_of` (as `TargetKind::Link { index: 0 }`) in `app/panel_input.rs`. Also add both to `hovers_link` in `app/chat_links.rs`.
- In `app/apps/channels/info.rs`, add a `pub(crate) struct InfoRepoSpot { link: Rect, arrow: Option<Rect>, url: String }`, kept as `InfoState.repo: Option<InfoRepoSpot>`. Clear it in `reset`, and add `set_channel_info_repo`. Re-export the type through `apps/channels/mod.rs`, `apps/mod.rs` and `app/mod.rs`, as `InfoSection` is. In `hovered_channel_info`, check the arrow first, then the link, then the headings. In `click_channel_info`, open the spot's URL with `self.open_link(&url)` before the heading fold check.
- In `renderer/channel_info.rs`:
  - `info_rows` takes the row width (`body.width()`) as well as the text width. It returns the rows plus an optional `RepoRow { index, link: Range<usize>, arrow: Option<Range<usize>>, url }`.
  - When PROJECT is open, a new `repo_row` adds the line after the section's details. It builds the link with `Info::new(room, theme).side_panel().link(slug, hovered)` and passes it through `detail_line`. It then pads with spaces to the arrow's start and pushes the button's span, using `app.host_icons()` and the hover from `ChannelInfoRepoArrow`.
  - A small `repo_spot(repo, body.rows(), first)` turns the columns into screen `Rect`s, or `None` once the row is scrolled off. `render_channel_info` passes the result to `set_channel_info_repo`, after clearing it at the top as it does with the headings.
  - Keep each function under 50 lines and update the module doc and its diagram.
- In `STYLEGUIDE.md` under "A channel's INFO", describe the repo row: the link, the arrow in the copy buttons' column, its hover, and when it is left out.

## Step 4: Tests

- New `renderer/tests/channel_info_repo.rs`, registered in `renderer/tests/mod.rs`, with these cases:
  - INFO for a project with `github: Some("o/r")` shows `o/r` under the project, with `↗` on that row.
  - The arrow's glyph sits in the same column as the PROJECT copy button's glyph.
  - Moving the pointer onto the arrow lights it with the `surface_hover` background and gives `hovers_link()`.
  - Moving onto the link underlines it.
  - With links held, a click on the link and a click on the arrow each open `https://github.com/o/r`, and neither folds PROJECT.
  - A project with no `github`, a bad slug, or no project draws no repo row and no `↗`, and a click there opens nothing.
- New desktop test `crates/surface/aura-desktop/src/shell/pointer/tests/info_repo.rs`, registered in `pointer/tests/mod.rs` and modelled on `info_copy.rs` and `queue_details.rs`. It gives `#zode` a project with `github: Some("o/r")`, holds links, clicks the hosted `Icon::Launch` glyph on INFO and asserts `opened_links() == ["https://github.com/o/r"]`.

## Gates and shipping

Run these from `repos/aura-harness`:
- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-app -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-app channels::`
- `cargo test -p aura-desktop info_`
- `bash scripts/check_file_size.sh`

Add `repos/aura-harness/changelog.d/channel-info-repo-link-with-open-arrow-rus482.md` with an `##### Added` entry, then call `git_ship`. No dependency changes, so hakari is untouched.

## What could go wrong

- RUS481 is editing the right panels' fold animations and may touch `renderer/channel_info.rs` or the INFO tests. If the queue reports a conflict, pull main and resolve it on this branch.
- Existing tests that compare whole `SetChannels` payloads could change if a test project folder sits inside a GitHub checkout. Test folders are tempdirs, so this is unlikely. Fix any such test by expecting the slug.
