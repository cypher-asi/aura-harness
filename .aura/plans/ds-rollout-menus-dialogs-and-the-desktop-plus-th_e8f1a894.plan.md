---
name: 'DS rollout: menus, dialogs and the desktop, plus the Settings and Profile area list'
overview: Finish the rest of my inventory sections on top of the queued Settings/Profile/dock work. Dialog titles and choices, list headings in the model selector, and menu columns move to the shared components and tokens. The desktop's code-block copy button gets CopyButton's check-then-revert behaviour, and the tab swipe moves to the design motion.
created_at: 2026-12-03T08:25:15Z
author: f5e6485f4fb120e05b4480afba015053ada788b6f222f19e4b321c5fcf1fd505
model: claude/claude-opus-5-5
machine: aura-rus287-f5e6
todos:
- id: area-list
  content: Settings/Profile area list names at NAME_COLUMN with a test
  status: pending
- id: dialogs
  content: Dialog and popup titles in heading_text; choice_line as Button Large; model selector groups as ListHeading with no blank row; tests
  status: pending
- id: menus
  content: Menu columns on tokens (GUTTER = ROW_INSET, marker = ICON_COLUMNS) with tests
  status: pending
- id: desktop-copy
  content: 'Desktop code copy button: CopyKey::HostedCode, HostedChat.copied, check overlay, revert after COPIED_FLASH; tests'
  status: pending
- id: tab-swipe
  content: Tab swipe on FOLD and fold_progress; widget and desktop tests
  status: pending
- id: docs2
  content: design-system.md decisions and done markers, changelog entry
  status: pending
- id: ship2
  content: fmt, clippy -D warnings, file-size check, tests; merge main; git_ship
  status: pending
---

# DS rollout: menus, dialogs and the desktop, plus the Settings and Profile area list

Finish the rest of my inventory sections on top of the queued Settings/Profile/dock work. Dialog titles and choices, list headings in the model selector, and menu columns move to the shared components and tokens. The desktop's code-block copy button gets CopyButton's check-then-revert behaviour, and the tab swipe moves to the design motion.

## Todos

- [ ] Settings/Profile area list names at NAME_COLUMN with a test
- [ ] Dialog and popup titles in heading_text; choice_line as Button Large; model selector groups as ListHeading with no blank row; tests
- [ ] Menu columns on tokens (GUTTER = ROW_INSET, marker = ICON_COLUMNS) with tests
- [ ] Desktop code copy button: CopyKey::HostedCode, HostedChat.copied, check overlay, revert after COPIED_FLASH; tests
- [ ] Tab swipe on FOLD and fold_progress; widget and desktop tests
- [ ] design-system.md decisions and done markers, changelog entry
- [ ] fmt, clippy -D warnings, file-size check, tests; merge main; git_ship

<!-- end of generated header: edit below -->

## Where things stand

My branch `aura/ds-rollout-settings-home-profile-rus287` already holds RUS277's components, RUS281's dock and my first pass:
- the dock as `Button::square`;
- Profile and Settings headings as `ListHeading`;
- the account commands as Small `Button`s.

It is in the merge queue and nothing of it is on `main` yet. This assignment is the same task with a wider scope, so I keep working on the same branch and ship it again, which updates its PR. The sections left to me are the rest of "Settings, Home and Profile", "Menus and dialogs" and "Desktop".

## Settings, Home and Profile: the area list

The left panel of Profile and Settings lists the app's areas with their names at `ROW_INSET`, while every other left-panel row's name starts at `NAME_COLUMN`.
- `render_area_list` in `renderer/shell/mod.rs` writes the names at `NAME_COLUMN`, leaving the icon column blank, as a plain heading does.
- A renderer test checks that the names start at the same column as the page's labels.

Home has no page of its own, so nothing in Home changes.

## Dialogs (`components/modal/`, `renderer/modals/`)

- **Dialog titles.** `Modal`'s title and `popup_block`'s title are headings in capitals, so both are drawn in `design::heading_text` (`list_secondary`) instead of `text`. Every dialog and popup menu takes this at once.
- **Choices.** `choice_line(key, label, color)` keeps its signature, so `approval.rs` and `power.rs` stay as they are. It now writes a `Button` Large reading `[Y] Allow once`: the button's text with its 2-column padding, in the answer's color. The answer keeps its color (Allow green, Deny red) instead of the button's muted rest color, because the color says what the answer does. This is recorded as a decision.
- **Model selector.** Each route's group name becomes `ListHeading::plain(group)`: capitals, heading gray, at `NAME_COLUMN`. The blank row between routes goes, per "no blank row after a section's content". The list's rows already put the label at column 4: the `› ` marker, then the `● ` check. Clicks still map, since row indexes come from the same list.
- **Other dialogs.** The sections inside the context, project-info and help dialogs come from `Info::section`. That component belongs to the info-panel rollout, so I leave it alone and say so in the report.
- **Tests:**
  - a dialog's title is in `list_secondary`;
  - a choice line is `Button` Large text in the answer's color;
  - model-selector group headings are capitals at `NAME_COLUMN` in the heading gray, with no blank row between groups.

## Menus (`components/menu/`, `context_menu.rs`, `slash_menu.rs`, `mention_menu.rs`)

Menus have no icon column, and they sit in their own frame.
- **Decision:** a menu row's label starts at `ROW_INSET` inside the border. A list with a selection marker (`› `) puts the marker in `ICON_COLUMNS` columns ahead of the name.
- Adding the full `NAME_COLUMN` would only widen every popup by three columns without lining anything up, since there is nothing beside a menu to align with.
- In code, `menu`'s `GUTTER` becomes `design::ROW_INSET` and the marker width is checked against `ICON_COLUMNS`.
- Tests: a context-menu row's label is at `ROW_INSET`, and the slash menu's name follows a two-column marker.

## Desktop

- **Copy button in the native chat (`chat/code.rs`).** The button gets `CopyButton`'s behaviour: the check shows at once, then reverts after `COPIED_FLASH`.
  - `copy_buttons.rs` gets a new key, `CopyKey::HostedCode { block, element }`. This only adds to it.
  - `copy_chat_code` stamps that key, so the copy is registered the moment it is clicked.
  - `HostedChat` gets a new field, `copied: Option<(u64, usize)>`, which the view sets while the flash lasts. This only adds to it.
  - The painter keeps the copy icon in its cached block paint. Each frame, while a code block's copy has just happened, it covers that icon with the code box's shade and draws a check in the accent, in a new `shapes::icon::check_in`. That is an outline drawn the way the icons are drawn, since there is no Carbon check icon.
  - The tick that ends the flash redraws, so the icon reverts.
  - Desktop tests: a click shows the check straight away; it is gone once `COPIED_FLASH` has passed.
- **Tab swipe.** The swipe already lasts 150 ms with a cubic ease-out, the same as the fold. `TAB_SWIPE` becomes `design::FOLD` and `swipe_progress` calls `design::fold_progress`. A widget test and a desktop `chrome/tabs` test assert that the swipe runs on the design motion.
- **Fold (`chat/fold.rs`).** Already on `FOLD` and `fold_progress`; nothing to do.

## Docs and shipping

- `docs/design-system.md`:
  - the three sections marked done;
  - the new decisions: choice colors, menu columns, the desktop check, and the dialog sections left to `Info`'s owner.
- Changelog: one new file, `changelog.d/ds-rollout-menus-dialogs-desktop-rus287.md`.
- Before shipping: fmt, clippy with `-D warnings`, the file-size check, and the tests of `aura-ui`, `aura-ui-widgets`, `aura-ui-terminal` and `aura-desktop`.
- Then merge `main` in and call `git_ship`.
