---
name: Rename a channel's slug from the edit-channel modal
overview: Make a channel's slug editable in the edit-channel modal. Every rename is checked and written under the channel store's write lock, so it can't race. Former slugs stay reserved and keep pointing at the channel, so anything that still names the old slug keeps working.
created_at: 2026-12-06T01:30:47Z
author: 63880c5a9ee339dbd2f4e407ff3a584e1809b83f0b2df4400e540c80cf3ba063
model: claude/claude-opus-5-5
machine: aura-rus522-6388
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: store
  content: 'Store: ChannelUpdate.slug, created_slug, rename.rs, locked update/update_with replacing stage_update, module docs, store tests'
  status: pending
- id: ui-types
  content: 'aura-ui: slug on UiEvent::UpdateChannel and ChannelCommand::SlugRefused'
  status: pending
- id: app
  content: 'aura-app: ChannelEdit.slug, SlugRefused error and command, update_with in write_moved, folder by slug_at_creation, app tests'
  status: pending
- id: tui
  content: 'aura-ui-terminal: editable slug, taken and refused hints, keep sent edit and reopen on SlugRefused, docs and tests'
  status: pending
- id: checks
  content: Run fmt, clippy, the four crates' tests and the file-size check
  status: pending
- id: ship
  content: Write the changelog.d entry, pull main, git_ship and report
  status: pending
---

# Rename a channel's slug from the edit-channel modal

Make a channel's slug editable in the edit-channel modal. Every rename is checked and written under the channel store's write lock, so it can't race. Former slugs stay reserved and keep pointing at the channel, so anything that still names the old slug keeps working.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Store: ChannelUpdate.slug, created_slug, rename.rs, locked update/update_with replacing stage_update, module docs, store tests
- [ ] aura-ui: slug on UiEvent::UpdateChannel and ChannelCommand::SlugRefused
- [ ] aura-app: ChannelEdit.slug, SlugRefused error and command, update_with in write_moved, folder by slug_at_creation, app tests
- [ ] aura-ui-terminal: editable slug, taken and refused hints, keep sent edit and reopen on SlugRefused, docs and tests
- [ ] Run fmt, clippy, the four crates' tests and the file-size check
- [ ] Write the changelog.d entry, pull main, git_ship and report

<!-- end of generated header: edit below -->

## What depends on a slug today

The slug is set once, in `ChannelStore::create` (`repos/aura-harness/crates/store/aura-store-db/src/channels/store.rs`). It is stored in two places. The `c/{id}` record holds it in `ChannelRecord::slug`, and the unique index row `s/{slug}` maps it to the channel id. Create checks uniqueness under the store's `write_lock`. `ChannelStore::update` cannot change the slug, and the edit form in `aura-ui-terminal/src/app/channel_form` shows the slug as a disabled field.

I traced every use of the slug. Almost everything else is keyed by the channel id: members (`m/`, `a/`), posts, seen marks, the UI's channel list, open channel, vault and queue tabs, the merge queue's channel targets and project folders (`factory/repos.rs`). Post mentions are agent ids. The `<channel>` prompt block (`channels/prompt.rs`), the relayed-message header, the welcome banner, INFO, the swarm graph, and error and assign messages all read `channel.slug` fresh from the record each time. So all of these follow a rename without further changes.

A few things cannot follow a rename safely:

- **The working folder of a channel without a project**, `<data_dir>/channels/<slug>/` (`channel_folder` in `aura-app/src/event_loop/channels/mod.rs`). The coordinator's agent row stores that path, and agents may be working in it. Moving it under them is unsafe.
- **Text that already names `#old`**: past posts, agents' chat histories and memories, plans, and cloud boot records (`cloud/boot/record.rs` stores a `ChannelNames { slug }` at boot).
- **Copies of the database**: the shadow copy (`aura-store-shadow`) copies rows as stored.

## Decision: old slugs keep pointing at the channel

A rename adds `s/{new}` and **keeps `s/{old}`** pointing at the same channel id. So `by_slug(old)` still finds the channel, and no other channel can ever take the old name. That last point matters most for the folder: if the old slug were freed, a new channel with that slug would share `<data_dir>/channels/<old>/` with the renamed one.

- A slug is free for channel X if it has no `s/` row, or if its row already points at X. That second case lets a channel rename back to one of its own former slugs.
- `ChannelRecord` gets `created_slug: Option<String>` (serde default, left out when `None`). The first rename sets it to the slug the channel was made with, and it never changes after that. A new method, `ChannelRecord::slug_at_creation()`, returns that slug, or the current one if the channel was never renamed. The app always names the channel folder after this slug, so a projectless channel keeps its folder through any number of renames.
- These rules go into the module docs of `aura-store-db/src/channels/mod.rs` (key formats, invariants, failure modes) and `aura-app/src/event_loop/channels/mod.rs`. The note in `update.rs` that says "A channel's slug ... never change" is rewritten too.

## Store: renames under the write lock

The work lives in `repos/aura-harness/crates/store/aura-store-db/src/channels/`.

- `ChannelUpdate` gets `slug: Option<String>` (serde default, skipped when `None`). `validate_update` refuses a malformed slug with `ChannelError::InvalidSlug`, using the same `valid_slug` rules as create.
- A new file, `rename.rs`, holds `stage_slug(&self, record, slug, batch)`. It reads `s/{slug}` and returns `ChannelError::SlugTaken` if the row points at another channel. Otherwise it sets `created_slug` on the first rename, sets `record.slug` and stages `s/{slug}` into the batch. If the new slug is the current one, nothing changes. `store.rs` stays under 500 lines.
- `update` and the new `update_with<E: From<ChannelError>>(id, update, now, extra: impl FnOnce(&mut WriteBatch) -> Result<(), E>)` both take the write lock. Under that lock they read the record, apply the change, stage the slug, run `extra`, and commit everything in one batch. `create` takes the same lock, so a rename can't race with another rename or with a create claiming the same slug.
- `update_with` replaces the unlocked `stage_update`. Its only caller is aura-app's `write_moved`, and the module docs listed its missing lock as a known way to lose writes. That failure-mode note is removed, and the `stage_update` tests in `tests/update.rs` are moved over to `update_with`.

## Shared UI types

- `UiEvent::UpdateChannel` in `aura-ui/src/events/event.rs` gets `slug: String`. The file is at 498 lines, so this adds exactly two (doc line and field). Its summary line changes in place to "slug, title, description and project".
- `ChannelCommand` in `aura-ui/src/events/channel_command.rs` gets `SlugRefused { channel_id, slug, reason }`. The session sends it when it refuses an edit's slug.

## App: applying the edit and reporting refusals

The work is in `repos/aura-harness/crates/surface/aura-app/src/event_loop/channels/`.

- `ChannelEdit` gets `slug: String`. The value is trimmed, and a blank slug keeps the current one. `ui_events/places.rs` passes the new field through.
- `update_channel` refuses a malformed slug before touching the store. `apply_update` puts the slug into the `ChannelUpdate`, so both the plain `store.update` path and the project-move path (`write_moved`, now `update_with` plus `stage_rows`) rename in the same batch as the rest of the edit. If the slug is refused, nothing changes.
- A new error type, `SlugRefused { slug, reason }`, maps `InvalidSlug` and `SlugTaken`. For a taken slug it looks up `by_slug` and names who holds it:
  - "#x is another channel's slug"
  - "#x was #y's slug before it was renamed, and still leads there"
  - "#x belongs to an archived channel"
- `handle_update` downcasts the error, the same way it already handles `CoordinatorBusy`. For a slug refusal it sends `ChannelCommand::SlugRefused` instead of `ShowError`. After a successful rename it logs `info!` with the old and new slug. The agent list it already sends carries the new slug to the UI.
- `make_folder` and the busy check use `before.slug_at_creation()`.
- `create.rs` `ensure_free_slug` names the holder in the same way, so a create that hits a former slug explains why.

## Terminal UI: an editable slug and errors in the modal

The work is in `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/`.

- In `channel_form`, the slug is now focusable and enabled when editing. The edit form starts on it, like every dialog starts on its first field. The edit form gets the same validity check as the create form (`SLUG_HINT` under the field, and a submit puts the cursor back on the slug). `submission()` sends the typed slug, and the title fallback uses it.
- The form gets `taken: Vec<String>`, the slugs of the other listed channels. `start_edit_channel` and `start_new_channel` fill it from `self.channels()`. A slug in that list is refused right away with "#x is another channel's slug". The session's check stays authoritative.
- The form gets `refused: Option<(slug, reason)>`. While the typed slug equals the refused one, the field shows that reason.
- When the form sends `UpdateChannel`, `form_outcome` in `form_modal/keys.rs` keeps a copy of it in the channels app state before closing. On `ChannelCommand::SlugRefused`, `commands/channels.rs` reopens that copy if it is for the same channel and no other dialog is open. The reopened form carries the reason, has the cursor on the slug, and keeps every other field as typed. In any other case the reason is shown as an error notification.
- The module doc in `channel_form/mod.rs` (lines 49-55) is rewritten to describe this behaviour.
- RUS521 is changing when this modal closes. I keep my changes out of `set_channels` and pull main before shipping.

## Tests

- **Store** (new `tests/rename.rs`, run in both modes):
  - A rename moves the slug, and both `by_slug(new)` and `by_slug(old)` return the same record.
  - Members and posts still resolve after a rename.
  - Taking another channel's current or former slug fails with `SlugTaken`, and nothing of the edit is written.
  - Invalid slugs from a table (`""`, `Bad`, `under_score`, 41 characters) fail with `InvalidSlug`.
  - Renaming back to one of the channel's own former slugs works, and `created_slug` stays the first slug.
  - Create refuses a former slug.
  - `update_with` commits `extra` with the rename, and writes nothing when `extra` fails.
  - Two threads racing to rename two channels to the same slug: exactly one succeeds.
  - Encoding: older rows decode with no `created_slug`.
- **App** (new `channels/tests/rename.rs`):
  - A rename shows in the summaries and the `<channel>` prompt, and `by_slug(old)` still resolves.
  - `channel_of` the coordinator and `member_ids` are unchanged.
  - A duplicate is refused with `SlugRefused` and leaves the title untouched.
  - An invalid slug is refused before the store is touched.
  - A projectless channel that is renamed, given a project, then has it cleared gets back its original `channels/<created slug>` folder.
- **TUI** (new `channel_form/rename_tests.rs`, since `tests.rs` is at 496 lines):
  - The edit form sends the new slug.
  - An invalid slug is refused.
  - A listed channel's slug is refused in the modal.
  - `SlugRefused` reopens the kept form with the reason and the user's other edits.
  - With no kept form, `SlugRefused` shows a notification.
  - The existing test `editing_keeps_the_channels_own_project_and_skips_the_slug` changes to expect the cursor on the slug.

## Checks and shipping

All commands run from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-store-db`, `-p aura-ui`, `-p aura-ui-terminal`, `-p aura-app`
- `bash scripts/check_file_size.sh`

The changelog entry goes in `repos/aura-harness/changelog.d/<branch tail>.md`. Then `git_ship`.
