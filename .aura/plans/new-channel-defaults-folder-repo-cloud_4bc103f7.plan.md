---
name: 'New-channel defaults: folder, repo, cloud'
overview: The new-channel form opens with no folder chosen, which it now requires, and no repo chosen. A new Repo chooser can use an existing repo (clone it, link it, or use the folder as it is) or init a new one, and agents run in the cloud by default. Behind the form, the app sets up the repo in the channel's folder before it creates the channel.
created_at: 2026-12-06T01:52:38Z
author: c2280f51709cc1e3bf06c4fb3760423b1940294a70a25cd954c062f17addd5d2
model: claude/claude-opus-5-5
machine: aura-rus528-c228
todos:
- id: start
  content: git_start_task for the new-channel defaults branch
  status: pending
- id: ui-type
  content: Add ChannelRepoSetup, parse_repo_url and the CreateChannel repo field in aura-ui, and update every constructor
  status: pending
- id: form
  content: 'Form: required folder, Repo and Repo URL fields, form-aware rows, Cloud default, with updated and new tests'
  status: pending
- id: backend
  content: aura-app repo_setup (guarded git, set_up), handle_create pre-check and wiring, with unit and event-loop tests
  status: pending
- id: invariants
  content: Declare repo_setup/git.rs in check_invariants.sh and docs/invariants.md
  status: pending
- id: changelog
  content: Write the changelog.d fragment
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests of the touched crates, file-size and invariants checks
  status: pending
- id: ship
  content: Pull main, resolve any conflicts, git_ship
  status: pending
---

# New-channel defaults: folder, repo, cloud

The new-channel form opens with no folder chosen, which it now requires, and no repo chosen. A new Repo chooser can use an existing repo (clone it, link it, or use the folder as it is) or init a new one, and agents run in the cloud by default. Behind the form, the app sets up the repo in the channel's folder before it creates the channel.

## Todos

- [ ] git_start_task for the new-channel defaults branch
- [ ] Add ChannelRepoSetup, parse_repo_url and the CreateChannel repo field in aura-ui, and update every constructor
- [ ] Form: required folder, Repo and Repo URL fields, form-aware rows, Cloud default, with updated and new tests
- [ ] aura-app repo_setup (guarded git, set_up), handle_create pre-check and wiring, with unit and event-loop tests
- [ ] Declare repo_setup/git.rs in check_invariants.sh and docs/invariants.md
- [ ] Write the changelog.d fragment
- [ ] fmt, clippy -D warnings, tests of the touched crates, file-size and invariants checks
- [ ] Pull main, resolve any conflicts, git_ship

<!-- end of generated header: edit below -->

## Where the form lives today

The new-channel form is `ChannelForm` in `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/channel_form/`. It runs in the zui dialog host (`zui_kit::modal`, through `form_modal`). The desktop app embeds the same `App`, so this one form is the desktop's form as well. Its fields are Slug, Title, Description, Project (a chooser of "None", each listed project and "New project", which opens the folder browser), and "Agents run" (Locally or In the cloud). The edit form adds Target branch.

Today `App::start_new_channel` preselects the project of the agent that was on screen before CHANNELS opened, and placement starts at Local. Submitting sends `UiEvent::CreateChannel`, defined in `crates/ui/aura-ui/src/events/event.rs`. The app handles it in `crates/surface/aura-app/src/event_loop/ui_events/places.rs` and `channels/handlers.rs::handle_create`, which calls `create_channel`.

Three facts shape the repo work:

- A channel's "repo" is its project folder's `origin` remote. INFO's GitHub link is read from it in `channels/project_repos.rs` and `git_files.rs`. Nothing in the app clones repos, runs `git init`, or creates GitHub repos (there is no `gh repo create` anywhere). Following the brief, init is therefore a local `git init`, and linking GitHub means setting `origin`.
- Every `Command::new("git")` outside a declared exception fails CI. The check is the §1 band in `scripts/check_invariants.sh`, and each exception needs a row in `docs/invariants.md` "Declared Exceptions" with a principle-level reason.
- `channel_form/tests.rs` is at 496 lines, so new tests go in new files.

## Decisions

These are recorded in the module docs as well: `channel_form/mod.rs` covers the form and `channels/repo_setup/mod.rs` covers the repo.

- **The folder is required.** The chooser keeps its place in the cycle. Its empty state reads "Choose a folder", with the detail "Required: Left/Right picks a project, New project picks a folder". A submit without a folder, or while "New project" is still waiting for its project, puts the cursor on the field. Only after such a refused submit does the error "A channel needs a folder" appear under it, so the form doesn't open in red. The field label becomes "Folder" in both forms. No project is preselected any more, so `project_before_channels` and the now-unused `agent_before_channels` go.
- **Repo is a new chooser** with three values: "None" (the default), "Existing repo" and "New repo". Under it is a "Repo URL" text field, which is disabled (Tab skips it, typing is ignored) while Repo is None. It takes `owner/name`, which is expanded to `https://github.com/owner/name.git`, or any `https://`, `http://`, `ssh://`, `git://` or `file://` URL, an scp-style `user@host:path`, or an absolute path. It refuses a leading `-`, whitespace and `ext::`. A refused URL says so under the field once typed and blocks submit.
- **Existing repo with a URL.** If the folder is inside a checkout whose `origin` is that repo, it is used as it is. If the checkout has no `origin`, the URL is added with `remote add origin` and then fetched. A checkout of another repo is refused. If the folder is not a checkout and is empty, the repo is cloned into it. If it is not a checkout and has files, it is refused and nothing is written. Two URLs name the same repo when their GitHub `owner/name` match, using `RepoSlug::from_remote_url` and ignoring case. Otherwise they are compared after trimming a trailing `/` and `.git`.
- **Existing repo with an empty URL** means "the repo the folder already holds". The folder must be in a checkout, and it is used as it is.
- **New repo** refuses a folder that is already inside a checkout ("choose Existing repo"). Otherwise it runs `git init --initial-branch=main` and makes an empty "Initial commit", so `main` exists for member worktrees. That commit uses git's configured identity, or `Aura <aura@localhost>` when `user.email` is unset. A failed commit becomes a warning, not a failure. With a URL, it also runs `remote add origin <url>`, which links the empty GitHub repo the user made. It never pushes: RUS523's queue change starts `main` on an empty GitHub repo.
- **Repo None** does nothing new, so a channel created without a repo behaves exactly as today.
- **Placement.** `ChannelForm::create` starts on "In the cloud", and the user can still flip it to Locally. `PlacementView::default()` stays Local, because it is used elsewhere. In the create form the folder rule covers "cloud needs a project", so that error shows only in the edit form.
- **Repo setup runs inline** in `handle_create`, before the channel is made. A clone has a 10-minute timeout and every other git command has 60 seconds, with `GIT_TERMINAL_PROMPT=0` and stdin null. The event loop waits on it. The module doc names this limit and a follow-up: run it on a task and come back through the loop.

## Event and type changes (`aura-ui`)

Add `crates/ui/aura-ui/src/events/channel_repo.rs`, exported from `events/mod.rs`. It holds two things:

```rust
pub enum ChannelRepoSetup { None, Existing { url: Option<String> }, Init { origin: Option<String> } }
pub fn parse_repo_url(text: &str) -> Result<Option<String>, RepoUrlError>
```

`ChannelRepoSetup` derives `Default` (None), `Debug`, `Clone`, `PartialEq` and `Eq`. Empty text parses to `Ok(None)`. Table-driven unit tests cover the parser.

`UiEvent::CreateChannel` gains `repo: ChannelRepoSetup`. Every constructor gets `repo: ChannelRepoSetup::None`: `places.rs` and the aura-app tests `agent_selection`, `channel_plan`, `channel_queue_clone`, `channel_queue_open`, `channels_projects` and `channels_projects_zode`.

## The form (`aura-ui-terminal`)

- In `field.rs`, add `Repo` and `RepoUrl`. `ALL` becomes Slug, Title, Description, Project, Repo, RepoUrl, Placement, TargetBranch. Add `CREATE` (everything but TargetBranch) and `EDIT` (everything but Repo and RepoUrl). Rows now depend on the form, so remove the static `index()` and `from_index()`. `ChannelForm` gets `rows()`, `field_at(row)` and `row_of(field)` instead, used by `modal.rs` (`text`, `text_mut`, `lowercase`, `cycle`, `action`, `submit`) and by the tests' `focus` and `form_focus` helpers. `text_index` gives RepoUrl slot 4, and `fields` becomes `[FieldText; 5]`.
- Add `channel_form/repo.rs`. It holds a `RepoPick` enum (None, Existing, Init), `cycle_repo`, `repo_field()` (whose detail line explains the choice), and `repo_url_field()`, whose placeholder depends on the choice and whose error comes from `parse_repo_url`. It also builds the `ChannelRepoSetup` to send.
- In `mod.rs`, `create(projects)` drops the preselected project and sets `placement: PlacementView::Cloud`. A new `submit_tried` flag is set in `CreateForm::submit`. `submission()` checks, in order: the slug, then the folder (create mode; Project when it is unset or New), then the URL (RepoUrl), then cloud without a project (edit only). It sends `repo`. The edit path stays unchanged apart from the label.
- In `modal.rs`, `project_field()` shows the empty state, and the folder error once `submit_tried` is set. `fields()` maps the form's `rows()`.
- In `app.rs`, `start_new_channel` calls `ChannelForm::create(self.project_list.every())`. Remove `project_before_channels`, and `agent_before_channels` in `apps/channels/list.rs` if nothing else uses it.

Several existing tests encode the old defaults and need updating. In `channel_form/tests.rs`, these are the submit tests that use `ChannelForm::default()` without a project, "agents start local", and the row helpers. In `app/tests/channel_form.rs`, these are the "Project"/"‹ None ›" labels, the valid-submit test (it now picks a project and expects Cloud), the Tab order, the cloud test's Tab count, and the test that the agent's project is preselected (it now asserts no folder). In `renderer/tests/channels.rs`, the label and chooser strings change. In `app/tests/channel_menu.rs`, `form_focus` changes.

New tests go in `channel_form/create_tests.rs`. They cover:

- The form opens with no folder, Repo None, the URL disabled, and Cloud.
- A submit without a folder is refused, focuses the folder, and then shows the error.
- New project still blocks.
- Existing repo with a URL, with `owner/name` and with an empty URL each send the right `ChannelRepoSetup`.
- New repo with and without an origin.
- A bad URL focuses RepoUrl.
- Leaving Repo on None ignores text left in the URL.
- Flipping to Locally sends Local.

An app-level test in the new `app/tests/new_channel_form.rs` drives keys from opening the form to `CreateChannel { repo: Existing{..}, placement: Cloud }`.

## Repo setup in the app (`aura-app`)

- `event_loop/channels/repo_setup/git.rs` runs git through a closed allowlist with timeouts. The allowed forms are `init --initial-branch=main`, `clone -- <url> <folder>`, `remote get-url origin`, `remote add origin <url>`, `fetch origin`, `rev-parse --show-toplevel`, `config --get user.email` and `commit --allow-empty -m "Initial commit"`. It has a unit test that the guard refuses anything else.
- `repo_setup/mod.rs` has `pub(crate) async fn set_up(folder: &Path, setup: &ChannelRepoSetup) -> anyhow::Result<RepoOutcome>`. `RepoOutcome` is Untouched, UsedAsIs, Linked, Cloned or Initialized, the last with an optional warning. It implements the rules in Decisions, and its errors name the folder and URL.
- `handlers.rs::handle_create(state, new, repo)` first runs a cheap pre-check: the slug is valid and free (expose `ensure_free_slug` as `pub(super)`) and a repo choice has a known project. That way a clone never happens for a channel that can't be made. Next it resolves the project folder under a short registry lock, which it never holds across an await, and runs `set_up`. On error it shows "Could not set up the channel's repo: …" and creates nothing. On success it calls `create_channel` as today, then shows the outcome with `ShowSuccess`, or `ShowWarning` when there is a warning.
- Add `repo_setup/git.rs` to the §1 band regex in `scripts/check_invariants.sh`, with a comment. In the same change, add a Declared Exceptions row in `docs/invariants.md`. Its principle-level reason: the user sets the repo up from the form before the channel or any agent exists, so there is no agent kernel to route through. It is user-side setup like `open_project`, with a closed allowlist and no push.
- Tests go in `repo_setup/tests.rs`, using real git in tempdirs with a local bare repo as the "remote". They cover:
  - cloning into an empty folder;
  - using as-is a checkout of the same URL;
  - linking a checkout with no origin;
  - refusing a checkout of another repo;
  - refusing a non-empty folder that is not a checkout, with nothing written;
  - an empty URL on a folder that is not a checkout;
  - init in an empty folder (HEAD on `main` with a commit);
  - init with an origin;
  - init refused inside a checkout;
  - None leaving the folder untouched.
- An event-loop test in the new `event_loop/tests/channel_repo_setup.rs` sends `CreateChannel` with Init, and with Existing, into projects opened in tempdirs. It asserts that the repo is there and the channel exists. A third case, Existing into a folder with files, asserts `ShowError` and no channel.

## Finishing

Write `repos/aura-harness/changelog.d/<branch>.md`. Then, from `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-terminal -p aura-app`, `bash scripts/check_file_size.sh` and `bash scripts/check_invariants.sh`. Pull main before shipping, because RUS521, RUS522 and RUS512 edit `channel_form`. Then `git_ship`.
