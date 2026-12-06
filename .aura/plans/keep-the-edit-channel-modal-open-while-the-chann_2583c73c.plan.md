---
name: Keep the edit-channel modal open while the channel updates
overview: Reproduce the edit-channel dialog closing when channel content arrives, fix whatever closes it so that only Save, Cancel, Esc or a press off the box closes a dialog, and pin that down with a test that runs every kind of channel update past every open dialog, in the terminal UI and in the desktop window.
created_at: 2026-12-06T01:29:47Z
author: 6f430e217fae47543ecf945fde289eeddfa964dde1fcf27d1741925d04668f7e
model: claude/claude-opus-5-5
machine: aura-rus521-6f43
todos:
- id: repro-app
  content: 'Write the App-level test: edit form open, channel traffic replayed, form unchanged and still drawn'
  status: pending
- id: repro-desktop
  content: 'Write the desktop Shell test: commands and frames with the form open, form unchanged and still painted'
  status: pending
- id: fix-cause
  content: Fix the command or paint path the tests expose
  status: pending
- id: fix-choose-model
  content: Make choose_model close only the model selector, not any open dialog
  status: pending
- id: sweep-dialogs
  content: Run the traffic sweep over every Dialog and the context menu and member card; fix any that close
  status: pending
- id: changelog
  content: Add the changelog.d entry
  status: pending
- id: checks-ship
  content: Run fmt, clippy, crate tests and the file-size check; pull main; git_ship
  status: pending
---

# Keep the edit-channel modal open while the channel updates

Reproduce the edit-channel dialog closing when channel content arrives, fix whatever closes it so that only Save, Cancel, Esc or a press off the box closes a dialog, and pin that down with a test that runs every kind of channel update past every open dialog, in the terminal UI and in the desktop window.

## Todos

- [ ] Write the App-level test: edit form open, channel traffic replayed, form unchanged and still drawn
- [ ] Write the desktop Shell test: commands and frames with the form open, form unchanged and still painted
- [ ] Fix the command or paint path the tests expose
- [ ] Make choose_model close only the model selector, not any open dialog
- [ ] Run the traffic sweep over every Dialog and the context menu and member card; fix any that close
- [ ] Add the changelog.d entry
- [ ] Run fmt, clippy, crate tests and the file-size check; pull main; git_ship

<!-- end of generated header: edit below -->

## What the code does today

The edit-channel dialog is a `FormKind::Channel` opened through the dialog host in `crates/ui/aura-ui-terminal/src/app/form_modal/mod.rs`. Its state is `App::form`, and the dialog on top is `ModalLayer::dialog` in `app/modal.rs`. Only `close_dialog` clears `App::form`. Opening another dialog with `open_dialog` also replaces it.

I read every caller of `close_dialog`, `open_dialog` and `replace_dialog`, and every handler in `app/commands/*` that `process_command` runs for channel traffic: `SetChannels`, the `ChannelCommand` variants, `SetAgents`, `SetProjects`, `SetActiveAgent`, approvals and notices. None of them closes the dialog directly. The only route I found from a session command to a closed dialog is `cmd_set_models` → `choose_model` (`app/slash/account.rs`), which calls `close_dialog` unconditionally once a pending model is ready. That closes whatever dialog is open, not just the model picker.

The desktop window (`crates/surface/aura-desktop`) wraps each tab's `App`. On every batch of commands it runs `Shell::commands` → `Tabs::apply` → `raise_alerts` → `forward_events`. On every full frame it runs `refresh` → `render_front`, then `share_channel_layout`, `sync_focus`, `set_every_project` and the hosted chat and panel views. So reading the code alone leaves two possibilities:

- The window (or the App through a path I missed) really closes the dialog.
- The dialog stays open, but the window paints the native chat or hosted panel lists over it, so it looks closed.

Either way, the build starts by reproducing the bug. The fix then goes where the reproduction points.

## Step 1: Reproduce, in the App and in the window

- **App-level test:** add `crates/ui/aura-ui-terminal/src/app/tests/dialog_survives_updates.rs` and register it in `app/tests` mod. It opens the edit form the way `tests/channel_menu.rs` does (`open_edit_form` on `app_with_projects_channel`), types into the title and moves the cursor. Then it feeds a busy channel's traffic through `process_command`:
  - `SetChannels` with changed members and status, and with the edited channel's title changed by someone else.
  - `ChannelCommand::Post`, `SetPosts`, `SetMergeQueue`, `MergeLive` and `PlanReviews`.
  - `SetAgents`, `SetProjects`, `SetActiveAgent` for the coordinator and for a member, `ForAgent` messages, `ShowWarning` and `SetModels`.
  - A `tick`, and a render with `drawn_text`.
- **What the App test checks:** `app.channel_form()` equals a clone taken before the traffic: same text, cursor and selection, and the same `form_focus`. `app.dialog()` is still `Dialog::Form`, and the drawn frame still shows ` EDIT #zode `.
- **Window-level test:** add the same check to `crates/surface/aura-desktop/src/shell/tests`, using the existing `stage()` harness. It opens the form in the front tab, sends the traffic through `stage.shell.commands(...)`, then draws frames with `stage.draw()`. It checks two things: the tab's `tui.open_form()` is unchanged, and the painted grid rows (`shown_row`) still show the dialog's title. The second check catches a dialog that is painted over rather than closed.

Whichever command or frame step makes either test fail is the cause. If it is a step in the window (a hosted chat or panel view painted without the modal's clip, or a router call into the tab's UI), the fix goes there. If it is in the App, it goes into that handler.

## Step 2: Fix the cause, and the rule behind it

The rule is that only the user closes a dialog: Save or Confirm, Cancel, Esc, a press off its box, or its close button. Session commands may change what a dialog shows, such as the project choices, but never close it or reset its fields.

- Fix the path Step 1 finds, with the smallest change in the file that owns it.
- In `choose_model`, close the dialog only while it is `Dialog::ModelSelector`. That way a `SetModels` that completes a pending sign-in leaves an open form alone. The same applies to `start_link` and `start_login` when they are reached from that command.
- If the cause is in painting, make the window skip the native chat or panel views for cells the modal covers. It should use the clip the App already records (`chat_clip`, `cover_list_bands`) rather than a new flag.

## Step 3: Other dialogs and popups

The sweep from Step 1 also runs with every dialog in `Dialog::ALL` open where a test can open it: help, model selector, folder picker, project info, the other forms (new channel, project, agent, secret, to-do), context, plan, merge entry and image. It checks that the dialog is still open after the traffic. It also checks the popups: the context menu (`app.context_menu()`) and the member hover card.

Any popup that turns out to close on new content gets the same fix if it has the same cause. One exception is intended: the merge-entry dialog's link actions (`follow_entry_modal_link`) close it on a click, which is user-driven and stays.

## Finishing

- Add a changelog entry at `repos/aura-harness/changelog.d/edit-channel-modal-closes-on-new-content-rus521.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop` (the latter if touched), and `bash scripts/check_file_size.sh`. Keep new test files under 500 lines by splitting them into a test module directory if needed.
- Pull main before shipping, because RUS512 is moving UI files to zui. Then ship with `git_ship`.
