# AURA Terminal Style Guide

This document defines the color palette and styling conventions for the
AURA terminal UI and the desktop window that draws it. The default theme
(`cyber`) is graphite and gray: the chrome is neutral, and color is kept
for status.

The sizes, spacing, motion and shared components (headings, rows, icons,
buttons, the copy button, tabs, the fold) are in the design system:
[`docs/design-system.md`](../../../docs/design-system.md).

**Buttons with an icon and a label**: the icon takes its two columns
(`ICON_COLUMNS`), then one blank (`ICON_GAP`), then the label, as a
row's icon and name do: `⧉  Copy`, `✓  Copied`, `→  Send Now`. The
desktop draws the icon across both of its cells, so the gap is the
blank after them. The gap belongs to the button: it lights and takes
the click with the icon and the label.

**Folds**: every collapsible opens and closes with one motion,
`aura_ui::design::FoldMotion`: 150 ms (`FOLD`), cubic ease-out
(`fold_progress`), the same opening and closing, its chevron turning and
the rows around it sliding together. The desktop draws it; the terminal
switches at once, as do folds done from the keyboard or a menu. A click
on a collapsible still opening or closing turns it back from where it
is, on the same curve, instead of jumping to its other end. Every
collapsible and how it moves is listed in
[`COLLAPSIBLES.md`](COLLAPSIBLES.md). The ATTACHED strip over the input
slides up out of the input box's rule and back down on the same motion
as attachments come and go.

## Palette

| Color      | Hex Code  | RGB               | Rust Constant | Usage                                  |
|------------|-----------|-------------------|---------------|----------------------------------------|
| Cyan/Green | `#01f4cb` | `(1, 244, 203)`   | `CYAN`        | The accent: status, the selected tab's border |
| Purple     | `#cb01f4` | `(203, 1, 244)`   | `PURPLE`      | Syntax keywords only, regular weight   |
| Red        | `#e06c75` | `(224, 108, 117)` | `RED`         | Failures only                          |
| White      | terminal  | `Color::White`    | `WHITE`       | The user's own words, and text on a selection fill |
| Light gray | `#f2f2f2` | `(242, 242, 242)` | `LIGHT_GRAY`  | The chat: replies, and what opens over it |
| Silver     | `#b3b3b3` | `(179, 179, 179)` | `SILVER`      | Lists and side panels: what an item is |
| Gray       | `#808080` | `(128, 128, 128)` | `GRAY`        | What is said about an item, and meta: times, counts, ids |
| Dim gray   | `#5a5a5a` | `(90, 90, 90)`    | `DIM_GRAY`    | Chrome: borders, rules, tree guides, the footer |
| Black      | `#191919` | `(25, 25, 25)`    | `BLACK`       | Background                             |
| Dark gray  | `#242424` | `(36, 36, 36)`    | `DARK_GRAY`   | Raised surfaces: code boxes, cards    |
| Graphite   | `#2e2e2e` | `(46, 46, 46)`    | `GRAPHITE`    | Hover fill                             |
| Slate      | `#383838` | `(56, 56, 56)`    | `SLATE`       | Selection fill                         |
| Jet        | `#000000` | `(0, 0, 0)`       | `JET`         | Selected text, on the accent fill      |

## Semantic Color Mapping

Use theme colors via `theme.colors.*`, never the constants, so the other
themes keep working:

| Theme Field     | Cyber      | When to Use                                          |
|-----------------|------------|------------------------------------------------------|
| `background`    | Black      | The main background                                  |
| `foreground`    | White      | The user's own words, and any text on a selection fill |
| `text`          | Light gray | The chat: replies, and documents, threads and modals opened over it |
| `primary`       | White      | Text sitting on a fill                               |
| `secondary`     | Gray       | The same step as `muted`. Not a separate text color  |
| `success`       | Cyan       | The accent: a status glyph, a selected tab's border, a value that needs the eye |
| `warning`       | Cyan       | The same accent as `success`. There is no blue       |
| `error`         | Red        | Failures only                                        |
| `pending`       | White      | Pending states                                       |
| `muted`         | Gray       | Terminal-face meta: times, counts, ids, prompts, inactive tabs, the qualifier after a name |
| `faint`         | Dim gray   | Chrome, not sentences: every panel border, rules, tree guides, the footer |
| `surface`       | Dark gray  | Raised rows                                          |
| `surface_hover` | Graphite   | Hovered rows and inactive tabs. Hover changes the fill only |
| `selection`     | Slate      | The selected row's fill                              |
| `on_selection`  | White      | The words and the meta on a selected row             |
| `on_text_selection` | Jet    | Selected (highlighted) text: a drag, a double click or Ctrl+A. It sits on the accent (`success`) fill; read both through `colors.text_selection()`, `selected_style` or `select_cell`, never per view |
| `list_primary`  | Silver     | A list item's first tier, its name or title, and a side panel's document |
| `list_secondary`| Gray       | A list item's second tier: its detail rows and previews |

## Usage Guidelines

### Weight and Slant

- No italics in UI chrome: steps, hints, notices and counts are upright.
  Italics are kept for markdown emphasis in replies.
- Nothing is bold. Not titles, headings, the active tab, markdown
  strong, syntax keywords, or an ANSI bold. A program's own bold is
  drawn at regular weight. The content face and the five grays do the
  separating.

### Faces

- The content face draws both lines of a panel item, at the grid's size,
  left-aligned in the columns they already occupy. Chat prose keeps its
  larger size and its wrap.
- The terminal face draws code, the terminal pane, tool output, and
  meta: times, counts, ids, prompts, tree guides, and the qualifier
  after a name.

### Two Tiers

The chat is read and the panels around it are scanned, so the chat
keeps the brightest gray (`text`) and every list and side panel sits a
step under it. A list item reads in two tiers, in any panel or drawer:

| Tier | Field            | Cyber              | What goes in it |
|------|------------------|--------------------|-----------------|
| 1    | `list_primary`   | Silver `#b3b3b3`   | What the item is: its name or title. An agent, a task, a to-do, a queued message's headline, a merge, a memory, a benchmark |
| 2    | `list_secondary` | Gray `#808080`     | What is said about it: its state, who has it, when, where it went, a preview. `RUS200 · working`, `reply from RE36, Reviewer`, `2h ago · agent · edited` |

To place a line, ask whether you could still tell which item it is
without it. If not, it is tier 1; if you could, it is tier 2.

- Tier 1 comes first and tier 2 under it. Every row a title wraps onto
  is tier 1.
- A name stays tier 1 whatever its state: done, stopped, idle, asleep.
  The marker and the second row say the state. `components::cell_style`
  puts every name in `list_primary`, unless it is drawn as a failure
  (`error`) or in the accent.
- `components::detail_row` draws the rows under a name in
  `list_secondary`. A row that reports a failure keeps `error`, and one
  in the accent keeps it.
- Meta on the terminal face beside a name (the time at the right edge,
  a count, an id, the qualifier after a name) is `muted`, the same step
  as tier 2.
- A selected row is one tone: both tiers and the meta are
  `on_selection` on the slate fill, which already says which row it is.
  Hover changes the fill only.
- A side panel's document (POLICIES, HOST, a channel's INFO, a QUEUE
  entry's detail) is built with `Info::side_panel()`, which draws its
  titles and values in `list_primary`. Labels, ids and notes stay
  `muted`.
- What opens over the chat or in its place (a thread, a plan, the
  RECORD and PROCESS views, a modal) is read like the chat, in `text`.
  A dialog's lead line, such as an approval's `run_command wants to:`,
  is `text` too.
- Menus and pickers are lists: the slash menu's command, an `@`
  member's code and name, a model, a folder and a context menu's label
  are tier 1; a command's description, a member's role, what a model
  still needs (`not pulled`, `/login openai`) and what a submenu entry
  adds (a workspace's title, an integration setting's value) are tier
  2. An argument hint stays `muted`. They stay on the terminal face.
- Steps in the chat are listed too: a group's summary (`Explored 4
  files, 2 searches`), a step's label (`Wrote types.ts`, `Thought 11s`)
  and the LOG tab's run title, turn prompt and step label are tier 1;
  progress (` · step 7 · 42s`), how a call went (` · 28s`, `exit 101`),
  `5 steps` and a LOG row's summary are tier 2, a failure keeping
  `error` and a warning `warning`. LOG's tokens, cost and time are
  `muted` meta.
- TASKS and the to-do drawer show a title whole. It wraps at spaces
  under its own first letter for up to four rows (`MAX_NAME_ROWS`), the
  last cut with `…`, then the detail row follows. On TASKS every row of
  a task keeps five columns clear at the right for its time, however
  the time reads, so the wrap holds still as the time changes. Other
  lists cut a title to one row with `…`.

Every theme keeps the three steps apart, `text` over `list_primary` over
`list_secondary`, and a test holds each theme to it.

### Status Indicators

- **Ready (`●`)** and **working (`⬢`)**: `success`
- **Status dot**: an entry's state as one glyph in one color, the text
  beside it uncolored. Filled `●` means it is there: `success` done or
  connected, `muted` waiting, `error` failed. Half-filled `◐` in
  `success` means under way, so it reads apart from done in the same
  accent. Hollow `○` in `muted` means not there or not set up. Every dot
  comes from `components::StatusDot` (a channel's QUEUE, the
  Integrations panel), so a state looks the same everywhere.
- **Waiting (`◐`)**: the accent (`success`)
- **Error (`✗`)**: `error`
- **Failed agent**: an agent that errored out is drawn in the Stop
  button's red until a new start or turn begins, never beside one: its
  rows and what its peers hear come from the one live state. It errors out by failing to
  start (its session won't open, its local model is down, the cloud
  refuses it), by failing to get a cloud machine, by a turn that ends
  in an error, or by stalling (the stall sweep gave up on it). All four
  look the same in all three places:
  - On PROJECTS its name is red and its icon column shows the agent dot
    (`StatusDot::Failed`, `●`) in red.
  - On a channel's MEMBERS (and INFO) its dot turns red, and its second row
    reads `Failed: <why>` in red, cut to fit, in place of its title.
    Pointed at or selected, the whole reason shows under the row,
    wrapped, in red on `surface_hover`.
  - Its chat shows the whole reason as an error: `✗ ` then the reason,
    both in red. Other harness notes keep `* ` in `muted`.

  The red is `failure_color(theme)` (`renderer/mod.rs`), the one the
  input's `■` stop button is drawn in, never a red of its own. Any new way an
  agent fails uses it and the same red dot.
- **Waiting for sign-in**: an agent the model refused for its sign-in
  (a 401, or a 403 that isn't Cloudflare's) is paused, not failed: its
  queue and the reports it owes are kept. On PROJECTS its name is in
  `warning`. On MEMBERS its second row reads `Waiting for sign-in` in
  `warning`, and pointed at, the line under it says it carries on by
  itself. Its chat says so as a warning. It carries on on its own once
  a model call works again or the user signs in.
- **Retrying**: an agent whose turn failed on an error reaching the
  model while it owes a report, or whose cloud start failed, reads as a
  failed agent, with the reason saying when it retries
  (`Retrying after an error (1/3) in 1 min: …`, `… Retrying the start
  in 1 min (try 1 of 3); its work waits.`). Past its last retry it
  fails as above.
- **Starting**: a channel member whose cloud machine is starting reads
  `Starting in the cloud…` in `muted` on its MEMBERS row, so a member
  still starting can't be mistaken for an idle one. Once its start
  panel is at a step, the row reads `Starting 5/9 · Preparing project
  snapshot · 1m 26s`, the whole line under the row when pointed at.
  A reconnect to a cloud turn, and a wake or node update before one,
  read the same way while their console runs: `Reconnecting 3/9 ·
  Uploading build 40% · 18s` (the percent in steps of five), the spinner
  in place of the dot so its time counts up. Once the console ends the
  row reads as before.
- **Cloud**: an agent that runs in the cloud has `☁` on every row it is
  on (PROJECTS, a channel's MEMBERS, its subagents), whatever it is
  doing, in a column of its own just left of the time or code
  (`components::CLOUD_COLUMNS`). Beside a time (PROJECTS) the column is
  the same on every row of a list: a time beside a cloud keeps all five
  of its columns (`TIME_COLUMNS`) however it reads. Beside a code (a
  channel's MEMBERS) the code is right-aligned in the list's code
  column, every code ending in one column, and the cloud stays just
  left of its own code. A long name is cut with `…` before the column,
  and the archive `✕` of a hovered row shows left of it (on
  the desktop, Carbon's outline `archive` icon in the same cell, spilling
  into the blank after it; `AgentButton::drawn`). It
  is in the accent (`success`) while the agent is active (working, in a
  turn, starting in the cloud, reconnecting or waiting for its machine)
  and `muted` while it is idle, asleep or failed (its red marker shows
  the failure). Another user's agent's cloud is `faint`, and the owner's
  name follows the agent's own, `faint` too. Plan mode's `(P)` comes
  right after the name, before an owner's name. While the hub couldn't
  bring the agent's cloud node up to its build, the cloud and a `!`
  after it are in the failure red (`☁!`), whatever it does: its turns
  run on the old node without the commit tools. A channel member's second
  row says `Node not updated: <why>; tools stay off until it's updated`
  while nothing else takes that row, and the chat gets one note when it
  starts failing. The next update that works clears both.
- **Benchmarks** never use `warning` in their detail and progress: a
  stopped or cancelled benchmark, a run that errored and the detail's
  notes read in the accent, and a failed check is an accent `▓` in the
  progress bar. The BENCH list's dot is the shared `StatusDot`, so a
  running benchmark is `Busy` (`◐`), as anything under way is.
- **To-dos**: the words are the first tier, `list_primary`, wrapped
  whole as in **Two Tiers**. The marker carries the state:
  `☐` pending in `muted`, `◐` in progress in the accent, `✓` done in
  `faint`, `⊘` cancelled in `faint` and struck
  through, `–` closed (settled with nothing to prove it done) in `faint`. Each state has its own shape, never only a fill, so an item in
  progress can't read as checked: no filled or crossed boxes. Past ten,
  the rest are counted on a `muted` `+N more` row. The TASKS tab
  draws a plan's todos and the agents' todo items the same way, with
  their boxes right under their group header's fold arrow. What the
  user asked has no row: each request's items stand for it, merged per
  agent since the list carries over between requests. Only a task an
  agent handed out is indented, one level (two columns) under the todo or
  item it does; one doing none sits at the left edge after the items.
  Work goes under the header of the plan it works on, below its todos,
  or else under a `No Plan` header. A handed-out task's mark says how it
  stands (the dots of the **TASKS** list below): the `success` dot only
  when done with evidence (every item proved, or its agent reported it
  finished), and a `muted` `–` for a task closed with nothing to prove
  it done (its turn ended, a later message or the startup cleanup
  settled it).

### Borders and Panels

- **Every panel**: `faint` border, and the input box's the same way. No
  panel is ever selected, so none is drawn as one. The accent is not a
  panel border
- **Menus**: `muted` border
- **Notices**: one too long for the row under the right column wraps in
  a box over the bottom third of that column's lowest panel: a menu's
  border on a `surface` fill, a blank column in from the panel's sides
  and standing on its bottom border. The fill hides the list under it,
  in the desktop too, where the list's rows are drawn taller
- **The to-do drawer, queue and benchmark panels**: the Chat panel's
  border, joined to it by `├`/`┤`. Each keeps the rule on its top with
  the main panel's borders off; its sides and bottom follow them
- **Border toggles**: Settings › Appearance turns each top-level panel's
  border lines on or off on its own (left, main, Kernel, side); off, the
  lines go blank and nothing moves
- **Approval dialog**: `warning` border
- **Code blocks and step rules**: `faint`
- **Spacing**: panels side by side sit one blank column apart and one
  column in from the screen's edges. A cell is about twice as tall as it
  is wide, so that matches panels stacked on rows that touch. The left
  panel and the right column run down to the input box's bottom border,
  level with it. The row under the panels is the footer lane: the dock
  under the left panel, the footer under the Chat column and a notice
  under the right column.
- **Padding**: a panel's body starts on the first row under its top
  border and runs to the last row above its bottom border. On the
  desktop the rows run on to those strokes, which sit in the middle of
  the border cells. Headings and text keep two columns from each side
  border: an info tab such as POLICIES, HOST or a channel's INFO, a
  record, file or thread opened over the chat, the chat, the terminal,
  the benchmarks, LOG's header, TIME's summary, the headers of the to-do
  drawer and the queue, the benchmark panel and the input box. Lists
  keep less: a list's rows start a blank column in and their fills run
  border to border, and the heads over a list's columns, such as LOG's
  and TIME's, line up with them. A list's lines share the body's height,
  so the last whole item meets the bottom border instead of leaving a
  gap. The chat runs down to the line over the input or the to-do
  drawer too, full bleed: the blank under its end is its runway, part of
  what scrolls.
- **Short screens**: the chat keeps `MIN_CHAT_ROWS` (4) rows of text
  under its full header bar, so it can still be read and scrolled. The
  panels docked under it give up rows first, shrinking in the order the
  to-do drawer, the input's extra rows, the plan bar, the benchmark
  panel, then the queue: fewer rows behind `+N more`, then the header
  alone. A maximized drawer still covers all but the chat's least
  (`renderer/column_rows.rs`).

### The Dock

The dock switches between the shell's apps, Home, Profile and Settings.
It is their three Carbon icons (`home`, `user`, `settings`) in the
footer lane under the left panel, on the row the model selector takes
under the Chat column. It has no frame and no labels, and the left panel
above it runs the full height of the column.

```text
┌──────────────┐ ┌──────────────────────────────────────┐
│ HOME         │ │ CHAT                                 │
│ ...          │ │ ...                                  │
│              │ ├──────────────────────────────────────┤
│              │ │ > message                            │
└──────────────┘ └──────────────────────────────────────┘
  ⌂    ☺▓   ⚙     qwen3:4b · auto thinking   ● Ready
```

- **Cells**: each is the design system's square icon-only button
  (`Button::square`, `ButtonSize::Square`): the icon's own two columns
  on one row, with no padding. A cell is about twice as tall as it is
  wide, so that is the grid's square, and every icon's cell is the same
  size. A front end painting the icon draws it at the small icon's size
  (`IconSize::Small.pixels`) in the middle of the cell, over its second
  column, which is left blank. The cells are three blank columns apart. A cell
  the lane can't fit is left out.
- **Colors**: a button's. At rest the icon is `muted` on no fill; under
  the pointer it takes the button's hover (`list_primary` on
  `surface_hover`). The app in front stays in the accent (`success`),
  under the pointer too.
- **No text on hover**: the pointer on an icon only fills its cell; the
  dock writes no name or tooltip beside it, and a click on a gap
  switches nothing.
- The dock shows whenever the left column does.

**Decisions** (RUS258, RUS281; change them here and in
`renderer/shell/dock.rs`):

- The icons are left-aligned, the first cell two columns in from the
  lane (`LEAD`: the footer's `EDGE_INSET` and a blank column), so each
  icon sits two columns in from the panel's side border, where a list
  row's text starts.
- The cells are spaced three columns apart (`CELL_GAP`), keeping the
  icons five columns apart.
- Hovering an icon shows no text beside it (RUS281): the icons speak for
  themselves, and the shortcuts and `/help` name the apps.
- Two columns by one row is the dock's square: square to within a pixel
  or two at every font size, and the icon inside it is drawn exactly
  square at the small icon's size (RUS287).

### Profile › Plans and Settings › Models

Profile's Plans area lists each linked plan under a heading of its own,
the provider and tier (`CLAUDE MAX 20X`, with `· email` after it when
two plans would read the same), as the page's ordinary rows:

```text
   CLAUDE MAX 20X
   Provider  Claude
   Plan      Max 20x
   Email     ada@x.com
   Token     ••••abcd
   Linked    2025-06-15 15:06 UTC
●  Status    active
   LINK A PLAN
   Claude      add another account
   ChatGPT     sign in
   OpenRouter  add a key
   MODELS
   Model defaults  in Settings › Models
```

- **Token**: only `••••` and the token's last four characters, ever. The
  UI is never sent more, so there is nothing to reveal.
- **Unknown**: a detail the plan doesn't carry (one linked before it was
  kept) reads `unknown` in `muted`, never a guess.
- **Status**: `active` with the accent dot; `plan usage not enabled for
  this app` or `sign in again: <reason>` with the error dot. A plan that
  needs a new sign-in is a row that starts it.
- **Link a plan**: one row per provider, each running what `/login
  <provider>` does (Home comes to the front for the sign-in). Claude and
  ChatGPT take several accounts (`add another account`); OpenRouter
  keeps one key (`replace the key`). A plan linked this way shows on the
  page as soon as the session sends the plans again.
- Settings › Account shows the same plan and link rows under the zOS
  sign-in, so the two pages never disagree.

The model defaults live in Settings › Models only: Model (opens the
model selector), Gate's next route while Gate picks (`muted`), Thinking
and Plan fallback. Profile keeps just the row that opens that area.

### Panel Headers

Every panel has its own header bar above its body: a bordered frame of
equal-width tab cells, then an info cell filling the rest of the width.
Most tab bars spread their tabs over the whole width. The Kernel panel's
KERNEL | MEMBERS | POLICIES | INBOX | MEMORY bar keeps its tabs at their own
width and leaves the rest to the info cell. On POLICIES that cell shows the
agent's `MODE/APPROVAL` on its right; the other tabs leave it empty and
show no count of their rows. MEMORY's short
label is `MMR`, since MEMBERS has `MEM`. Bars
without tabs (a record or file shown over the chat, a member's chat, a
benchmark or a flow) show a title on the left of the info cell. An
open channel's bar shows CHAT and TERMINAL from its left edge, with no
`#channel` title before them, and the channel's title in its info cell.
A title reads like a tab label, in capitals
(`header::Title::Name`): `REVIEWER`, `COMPARE 2`, `RECORD #60`. A file's or
an image's path is the one title kept as it is (`Title::Path`), since
case matters in a path.

```text
┌──────────┬──────────┬───────────┐
│   CHAT   │▓TERMINAL▓│  PLANNER  │
└──────────┴──────────┴───────────┘
┌─────────────────────────────────┐
│ body                            │
```

```text
┌──────────┬──────────┬──────────┬──────────┬────────────┐
│  KERNEL  │▓MEMBERS ▓│ POLICIES │  INBOX   │            │
└──────────┴──────────┴──────────┴──────────┴────────────┘
```

The MEMBERS tab lists the agent on screen, which leads its run, then the
agents the run brought in, each indented under the agent that started it.
Its rows use the Processes tab's status glyphs, and `lead`, `task` or
`agent` with the time worked in place of a row's time.

The POLICIES tab is an info body (see Panel Bodies) in sections: STATUS,
CAPABILITIES, TOOLS, ALWAYS ALLOW, SESSION GRANTS and INTEGRATIONS.
TOOLS rows mark each tool `✓`, `?` or `✗` in the accent, then give its
state (`on`, `ask`, `off`) and the deciding rule in `muted`. Only what
weakens the guardrails takes the accent: `yolo`, commands that can't be
confined, no live prompts. The header's `MODE/APPROVAL` info stays
`muted`.

The INBOX tab lists the threads of mail between the agents of the run,
the most recently active first. A thread row starts with the unread dot
`●` in the accent (`success`, a space once read) and the fold arrow
`▸`/`▾`, then the subject and its `(count)`; the
participants (`Lead ↔ scout`) and the `HH:MM` of its newest message sit
on the right. An unfolded thread lists its messages under it, indented:
an optional `↩` for replies, `from → to`, a preview cut to fit and the
time. Counts, participants, names and times are `muted`; the subject
and preview, which tell the rows apart, are `list_primary`. Rows
highlight like MEMBERS rows.

```text
 ● ▾ Review parser changes (3)   Lead ↔ scout  12:04
       Lead → scout   Please check the tokenizer…  12:01
     ↩ scout → Lead   Found two issues: …          12:03
   ▸ Benchmark run (1)           Lead → bench  11:50
```

The MEMORY tab lists the memories of the agent on screen, the most
recently changed first, two rows each. The first row is a muted `◆` and
the memory's text on one line in `list_primary`. The second is a
`detail_row`: when it last changed (`relative_time`), by whom (`agent`,
`user`, `extracted`, `migrated`), `added` or `edited`, and its tags, all
in `list_secondary`. Rows highlight like MEMBERS rows and sit centred at the list pitch
(`Body::items`, as a channel's HISTORY). The wheel scrolls the list
without moving the highlight (`WheelViews`).

```text
 ◆  Deploys go through staging, then prod
    2h ago · agent · edited · deploy
 ◆  The API runs on port 8080
    3d ago · user · added
```

A click opens a memory's history in the tab: a `← MEMORY` row in `text`,
underlined under the pointer, which goes back to the list; a `muted`
title (its id and its change count); the memory's text now or
`Removed.`; then each transaction about it, oldest first, as
`#seq added/edited/removed/imported · who · when` in `list_primary`. The
text the transaction set follows it, indented and `muted`. The wheel
scrolls the history. A memory's history comes from the kernel's record,
so a cloud agent's memories show once its record is copied back.

Opening a thread or a message shows the conversation over the chat,
headed `THREAD` and its subject, in capitals, with its message count.
Each message has a `▸`/`▾ from → to · HH:MM` header (` · reply` for replies), on the
selection fill when highlighted; a folded message shows a preview in
`list_secondary` after its header, an unfolded one its text indented
two columns. Headers and text are `text`, as the chat is. `n`/`p`
move between messages, ⏎ or Space folds one, `e`/`c` unfold or fold
them all, and Esc closes the view.

- **Frame and dividers**: `faint`
- **Selected tab**: an accent border around the cell, from divider to
  divider. The label is `text`, with no fill and no bold
- **Hovered inactive tab**: `surface_hover` fill with a `muted` label
- **Other tabs**: `muted` label, no fill
- **Title**: `text` in capitals, no fill and no bold, like the selected
  tab's label; the desktop draws it in the tab labels' face and size, in
  a box outlined in `faint`
- **Info cell**: no fill; counts and facts (`128 LINES`, `MODE/APPROVAL`, a member's code and role) in secondary terminal text (`HeaderInfo::count`, `HeaderInfo::fact`, `design::header_fact_color`), the desktop setting it in the terminal face (`TYPE_CODE`); a status in its own color, unread mail and trace issues in `warning`

Narrow bars drop the tab padding, then switch to three-letter labels
(`short_label`), and give the info cell's room to the tabs when it would be
under three columns. A bar ending in buttons tightens the buttons before
it shortens a label: whole labels come before padded buttons.

#### Tabs

Every tabbed panel bar draws its tabs with one component, nested in the
panel's header: `renderer::tabs::Tabs` in the terminal, and
`chrome::tabs::TabStrip` in the desktop, which draws over the frame the
terminal UI leaves it. No panel draws tabs of its own: the tab layout,
the shown and hovered styles and the accent border all live there. The
agents, chat (its app bar and a channel member's bar), Kernel and side
panels use it. The BENCH run chips, the model picker's Ready/Sign in
toggle and the REPO filters are selectors, not panel tabs, and keep no
accent border.

When another tab is shown, by a click, a key (Alt+digit, Shift+Left/Right)
or the front end, the accent swipes from the old tab to the new one
(`animation::TabSwipe`). Both ends of the border move together: the old
tab drains toward the new one while the new one fills from the side the
light comes from, so the lit border is always one tab long, with no gap
and never two tabs lit whole. The swipe takes `TAB_SWIPE`, 150 ms, eased
out (cubic): it moves on the first frame and settles softly. A switch
during a swipe goes on from where the border is. The label's color
follows the shown tab at once; only the border moves. A bar that was not
on screen the frame before, or whose tabs changed, shows the border at
rest.

```text
┌──────────┬──────────┬──────────┐
│   CHAT   │ TERMINAL │ PLANNER  │
└──────────┴──────────┴──────────┘
      ^^^^^^^^^^^^                  swiping right: CHAT drains, TERMINAL fills
```

The terminal moves the border a whole cell at a time, a column or two a
frame: a cell has one color, and half-line glyphs would leave a hole in
the frame's line. The desktop moves each box's top and bottom strokes to
the pixel and lights a side while the border still reaches it; the gap
between two boxes never lights.

The side panel's bar labels FILES, REPO, TRACE and TASKS, then ends in
icon tabs and buttons, each a cell after a divider of its own: `⤢`
against the border, `*` (`ALL`) left of it, left of that HOST, drawn as
its icon `🖥`, and left of HOST PROCESSES, drawn as its icon `∿`
(`Icon::Activity`, Carbon's `activity` pulse in the desktop). The icons
are tabs like the others, lit, hovered and clicked the same way, and
centered in their cells; like every icon tab they show no name or
tooltip. The cells are padded while the tabs fit beside them in full,
then shrink to their glyphs, and on a bar narrower still `⤢` goes.

```text
│FILES│REPO │TRACE│TASKS│ ∿ │ 🖥  │ * │ ⤢ │
│FILES│REPO │TRACE│TASKS│∿│🖥 │*│⤢│
```

Every label in that bar shows in full at the widths the app opens at.
PROCESSES is the one tab drawn as an icon for it: it has the longest
label, and a terminal bar's cells are all as wide as its widest label,
so without it the cells are five columns, not nine. Its job, live turns,
agents and commands, reads clearly as a pulse. FILES would read as a
folder just as well, but leaves PROCESSES setting the cells' width. The
terminal shows the four labels in full from a 34-column bar (36 at the
default 24% of a 150-column screen). The desktop's boxes are wider (a
letter of padding each side, and square icon buttons), so where the
front end draws the bars the right column opens at least 42 columns wide
(`renderer/columns.rs`) while the Chat panel has the room; a divider
the user dragged keeps its place. Narrower bars fall back to the short
labels (`FLS`, `RPO`, `TRC`, `TSK`). The tab boxes are exactly as tall
as the icon buttons beside them: one label row in the terminal, the
design system's icon button square (`icon_button_side`) in the desktop.

The agents panel's bar labels CHANNELS, PROJECTS, AGENTS and FLOWS,
then ends the same way in three icon tabs, each in a cell of its own:
ARCHIVE's `📦`, INTEGRATIONS' `🔌`, then BENCH's `🔧` against the border.
The icons are `Icon::Archive`, `Icon::Plug` and `Icon::Tools`, written
through `App::icon` (Carbon in a terminal whose font has it) and drawn
as Carbon's outlines by the desktop. All light as the labelled tabs do
when shown or under the pointer, and an icon tab shows no name under
it. Alt+1 to Alt+7 keep their numbers (CHANNELS 1, PROJECTS 2, AGENTS 3,
BENCH 4, ARCHIVE 5, INTEGRATIONS 6, FLOWS 7), so a tab that turns
into an icon keeps its key.

AGENTS lists the programmed agents (`docs/programmed-agents.md`) among
the others, each marked with the settings icon instead of `@`, with its
running instances one level in under it: a status dot, what it serves,
what it does now and its code (`MRU1`, `SUP1`).

```text
│ CHN │ PRJ │AGT │FLW │ 📦 │ 🔌 │ 🔧 │
```

Under the bar the panel shows the shown tab's list and nothing else: no
heading for its own list or any other tab's. The bar is the one way to
the other lists (Alt+1 to Alt+7 aside).

### BENCH

BENCH lists every benchmark, newest first, with "+ New bench" pinned to
the bottom. Each item takes two rows, laid out like a channel's MEMBERS:
the status dot in the icon column, the name (what the benchmark ran) in
`list_primary`, stopped or not, a
`muted` fold arrow (`▸`/`▾`) after it when it has agents to unfold, and
its number at the right (`#3`); then, in `list_secondary` under the name
(`components::detail_row`), what it compares, its result and when it
started (`components::relative_time`), cut with `…`.

```text
●  fix the parser ▾                     #3
   gate vs opus-5-5 · A 3–1 B · 2 h ago
   ├── A · gate                          A
   │   1/2 runs · checks 1/1
   │   └── a-1 · fix the parser        a-1
   │       ✓ check · $0.41 · 3 h ago
```

- **The dot** is the shared `StatusDot`: `Waiting` until a run starts,
  `Busy` while runs go, `Ok` done with every run clean, `Failed` when a
  run errored or failed its check, `Off` (hollow) once stopped or put
  away. A stopped benchmark's name is `muted`.
- **The result** is the judge's `A 3–1 B`, else the checks
  (`checks 7/10`), else the runs ended (`4/10 runs`).
- **Agents** of an unfolded benchmark hang from its name on two rows
  too, the guides running on through the second: an arm's (its letter at
  the right, its runs and checks under it), a run (its name at the
  right, the spinner while it works, its check, cost and time under it)
  and the agents a run spawned, `muted`, with their title.
- The whole item is one row of the list: the wheel, a click or the
  pointer on either of its rows move by item, and the wheel never moves
  the highlight. A click on the icon column folds or unfolds.
- In the desktop an item is 2.5 grid rows tall, its two lines 1.25
  each, as MEMBERS' are (see the list spacing at the end).

### Flows

The app was called Workflows; only its name on screen changed. In code
it is still `AgentsTab::Workflows`, `app/workflow/` and the workflows
store, so saved flows load as before.

FLOWS lists every flow on two rows, as MEMBERS draws a member:
the first a `list_row` with the shared `StatusDot` in the icon column
(`◐` `success` while a run is under way, hollow `○` `muted` disabled,
`●` `error` enabled with a failed last run, else `●` `success`), the
name, and at the right end how many steps it has (`7 nodes`, `1 node`);
the second a muted `detail_row` with how its last run went, through the
shared `relative_time` (`last run ok · 5 minutes ago`, `never run`).
What starts it (`schedule · every 1h`, `webhook`) and when it runs next
(`next 14:00`, `next Nov 29`, `—`) are not on the list: the main area
says them, in its title and the view shown while its canvas opens. The
search row on top ends in the `+` that makes a new flow. Only the
visible flows' rows are built.

```text
●  nightly-build                           7 nodes
   last run ok · 5 minutes ago
○  deploy-hook                             3 nodes
   never run
```

FLOWS behaves like the other apps:

- **Something is always open.** Coming to FLOWS, or its list
  arriving while it is in front, opens the highlighted flow, else
  the last one listed, as CHANNELS opens its channel. The lit row is
  the open flow. A flow just made (`+` or `Duplicate`) opens
  once listed. One deleted, here or elsewhere, closes with its canvas
  and the highlighted one opens in its place.
- **It keeps its place.** Leaving for another app keeps the open
  flow, its canvas, view, panel and runs, out of sight: it takes no
  keys or pointer there and the desktop draws no canvas over the other
  app. Coming back shows it as it was left. It is remembered for the
  run only, as BENCH's view is; only CHANNELS and PROJECTS are saved
  for the next run. An agent the session puts on screen (a run log's
  `open chat`, a notification) brings PROJECTS, or ARCHIVE, forward
  with it, as from BENCH, and the flow waits there.
- **No keys or hints of its own.** A click opens a flow, a click
  on `+` makes one, asking for its name on the input line. A row's
  right-click menu holds `Open`, `Rename` (asking for the name the
  same way), `Duplicate`, `Turn on` or `Turn off`, `Run now` and
  `Delete`, which asks `Delete "name"? y/N` on the input line and
  deletes only on `y`. The chat says `Pick a flow on the left to
  open it.` with nothing open, and the input's placeholder `A flow
  has no chat; / runs a command` with one open, as BENCH's does. The
  canvas keeps its own editing keys (see Flow Canvas), as GRAPH
  keeps its own; Esc never closes the flow.

### Channel Groups

CHANNELS can sort its channels into the user's groups, such as
`companies` or `personal`. The ungrouped channels come first, with no
heading, so a list with no groups looks as it always did. Each group
follows in the user's order, right under the row before it, under its
heading, the standard list heading (`components::ListHeading`): its
chevron in the icon column, its name in capitals where channel names
start, and how many channels it holds at its right end, in `muted`,
folded or not. A click on a heading folds or opens its group, which
keeps the fold. Inside a group, channels keep the user's dragged order.

A channel's row and a group's heading are both handles, dragged as
PROJECTS' rows are: lit while they go, with the edge they go to
underlined in the accent. A channel dragged onto another takes its
place and joins its group, or leaves its group for the ungrouped
channels; over a heading from above it goes first in that group (a
folded one opens), and from below it goes last in the section above.
A group's heading drags the whole group, its channels with it, among
the other groups; the ungrouped channels always stay on top. The new
order and groups are kept with the saved selection, and Esc puts both
back mid-drag.

```text
 #  zode
 ▾  COMPANIES              1
 #  acme
 ▸  PERSONAL               3
```

Everything else is in the right-click menus, the standard menu:

- A group heading: `Rename`, `New group`, `Remove group`.
- A channel: `Edit channel`, `Move to group` with a `›` and a submenu of
  the other groups and `New group`, `Remove from group` while it is in
  one, `Archive channel`.
- The list's empty part or a gap: `New group`.

A group is renamed in place, never in a dialog: its heading turns into
the name as typed, with the cell at the caret lit, and takes the keys
before the chat input. Enter keeps the name, Esc puts the old one back,
and a press anywhere else or leaving CHANNELS keeps it. An empty or
unchanged name keeps the old one; one another group has (ignoring case)
is refused with a notice and the editing goes on. A new group is called
`New group` (then `New group 2`, …) and opens straight into renaming.
Removing a group asks nothing: its channels stay, ungrouped.

A channel is in one group at most. Groups are the user's layout, like
the dragged order: they are kept with the saved selection
(`ui_selection.json`), the same in every desktop tab, and the session
knows nothing of them. CHANNELS lists only channels that are not
archived, so an archived channel leaves its group's rows. A terminal and
a desktop run on one data directory at once write the file in turn, the
last write winning.

A channel with agents at work ends its row in how many, ` 2 ` at the
right edge as a row's time is, and nothing while none is. The pointer
on the count lights the row and opens a card right of it, its top on
the row, in the popup frame. The agents are grouped by where they work,
branch aside: the repo, the folder and `Local` or `Cloud`. Each group
shows its repo, then its folder (home as `~`) with `Local` or `Cloud`
muted under it, once, then how many agents work there (`1 agent`,
`3 agents`) in `muted`, a blank line, and each agent: its code in
`muted` and its task title in `text`, then its own branch, muted, after
the branch icon. An agent with no branch shows its heading alone.
Agents in one place, the usual case, make one group; agents in several
make one group each, a blank line between them, in the order they
first appear. Agents the screen has no room for give way to `+N more`.
Leaving the count or the window closes it, and so does the count
dropping to 0. The desktop draws the same cells with the branch and
folder as Carbon icons.

```text
 ⠹  zode                     2 ╭──────────────────────────────╮
 #  docs                       │ ⎇  cypher-asi/aura-harness   │
                               │ 🗀  ~/code/aura-harness       │
                               │    Cloud                     │
                               │ 2 agents                     │
                               │                              │
                               │ RUS431 VM login token issue  │
                               │ ⎇  aura/vm-login-rus431      │
                               │ RUS429 Open chats by name    │
                               │ ⎇  aura/open-chats-rus429    │
                               ╰──────────────────────────────╯
```

The hover cards (this one, the member card below and the context card
above the context ring) share one popup component (`components::render_popup`, in `aura-ui-widgets`): a rounded
border in `faint` round `surface` with a blank column inside each side.
The desktop gets the popup's edge characters (`aura_ui::popup::
PopupEdge`) instead and paints one border 1 px thick (at the default
size, scaled with the panel lines) on the card's outside, its corners
rounded to a 3 px radius, the fill running up to it and following the
curve, with no line inside.

A member's row in a channel's MEMBERS is named by the title of its task
(`channel_member_row_name`: the task handed to it, else its own title,
else a subagent's subtask), cut with `…` before its code, which already
says what kind of agent it is; a member with none yet, as one still
starting, is named by its permanent agent (`subagent`, else its name).
The programmed rows keep their names, and INFO's coordinator its
permanent agent. Its second row says what it does: its step while it
works, else `✓ Done`, `Working…` or `Idle`; it never repeats the
title. ARCHIVED names its members the same way, with `Done` under them.

A member's subagents show under it in MEMBERS while they work, as
PROJECTS shows an agent's spawns: each in the tree lines from the
member (`├──`, `└──`, the spinner standing in for the line's end while it
works), named by its subtask with its code at the right, its step on
the row under it. The member's chevron starts open over them; a click
folds them away until it is opened again, and the member spins while a
folded subagent works. Once a subagent finished and its report reached
its member the hub archives it, and its rows leave; ARCHIVED never
lists subagents.

The pointer on a member's code in a channel's MEMBERS lights its row,
underlines the code (in its own gray, as an agent code in the chat
underlines) and opens the member's card left of the panel, its top on
the row, in
the same frame: its code in `muted` and its permanent agent, its task's
whole title in bold, wrapped onto as many rows as it takes and never
cut, with what was asked in `muted` under it (4 rows at most),
its todos under `Todos · 1 of 3 done`, each with its marker, and how
many messages wait for it. A member with none says `No task`, `No
todos` and `Nothing queued`. The card's task title is the one that
names the member's row, by one rule (`aura_ui::member_card::shown_title`):
once the member reported it finished, the card keeps it after a green
`✓` before the bold title, its later rows hanging under the title's
first word, and the row's second line says `✓ Done`, until new work
comes. The title, the description and the todos' text
are prose, on the content face, which the desktop sets in its
proportional face; the rest of the card stays monospace. Its todos show from startup on, sent for every
member at rest. Leaving the code or the window closes it,
and so do a modal and the member leaving the list. The rest of the row,
its name and its second row light it without the card.

The member's name on that first row is a link to the same card: under
the pointer it is underlined, as the code is, and the row lights; a
click opens the card in the app's standard dialog, titled `MEMBER`,
with a close button, over the Chat panel only, so MEMBERS stays in view
beside it. Its lines are the hover card's, built by the same code, and
it scrolls when the card is longer than the room. Esc, a press off its
box or its close button closes it. A click anywhere else on the row
(its icon, past its name, its code, its second row) opens the member,
as before. Archived members and the programmed rows have no card, so
their names are no link.

Its last block is the member's session and workspace, a fact a line,
the label in `muted` padded to 9 columns and the value in `text`: the
models its session's calls went to (`Model`, or `Models` for more than
one), its tokens (`12.4k in · 3.1k out`) and cache (`1.2M read · 84.0k
write`), written as the status line writes them, its cost as `/cost`
writes it, how long its session has run (`Session  1h 12m`), and its
repo and branch from its row. Before the UI knows of a model call the
usage lines are one muted `No model calls yet`; a cost no call had a
price for reads `Not priced` in `muted`; with neither repo nor branch
known one muted `No repo or branch` stands for both, and a value alone
unknown leaves its line out. The branch is text, not a link: the card
closes as the pointer leaves the code, so nothing on it can be clicked.

```text
╭──────────────────────────────────────────────╮
│ RUS433 rust-engineer                         │ ●  Member hover card  RUS433
│                                              │    Idle
│ Member hover card                            │
│ Hovering a member's name in the Members      │
│ panel shows a card…                          │
│                                              │
│ Todos · 1 of 3 done                          │
│ ✓ Read the channel card                      │
│ ◐ Draw the member card                       │
│ ☐ Ship it                                    │
│                                              │
│ 2 messages queued                            │
│                                              │
│ Model    claude-opus-4-1                     │
│ Tokens   12.4k in · 3.1k out                 │
│ Cache    1.2M read · 84.0k write             │
│ Cost     $1.24                               │
│ Session  1h 12m                              │
│ Repo     cypher-asi/aura-harness             │
│ Branch   aura/member-card                    │
╰──────────────────────────────────────────────╯
```

### Integrations

INTEGRATIONS lists every integration (`docs/integrations.md`), one row
each, as the other lists draw theirs (`list_row`): a dot in the icon
column, then its name, starting where every list's names start (as in
MEMBERS). No per-integration glyph is drawn, and nothing else goes on
the row, no description, status or action. The dot is the shared `components::StatusDot`
(`aura-ui-widgets`), as a channel's QUEUE marks its merges: `●` in
`success` connected, hollow `○` in `muted` not connected, `●` in
`error` failed, `◐` in `success` while a Connect or Test runs. On a row
lit in the selection's colours the dot takes them too, as every list's
icon does.

```text
 ●  GitHub
 ○  boxd
 ●  Runpod
```

What can be done with one is in its menu, as for a project: a click or
a right click opens it at the pointer. It holds `Connect`, `Settings`
with a `›` and a submenu of
the settings, each with its current value, `Test` and `Disconnect`,
only those that apply. No letter key runs an action. Connect asks for
the key in the input, masked like a password; a CLI login says what to
run instead. What an action said shows once as a notice.

### Panel Bodies

Below its header bar every panel draws its tab in the same body
(`chrome::Body`): the tab's rows, padded as above, and a scrollbar on
the right border when they overflow. That scrollbar drags in every
panel as it does in the chat (`app::scrollbar`): a press on its thumb,
or on the blank column every row leaves beside it, takes hold of it
rather than the row under it, and dragging scrolls the tab by its own
rows, a day heading or a merge on QUEUE, the wheel's way, so no
highlight moves. No body spells out its keys or
what a click does; its text names things and gives their state.
What the rows are depends on what the tab shows:

- **Lists** (SANDBOX, REPO, PROCESSES, TRACE, TASKS, KERNEL, MEMBERS, INBOX,
  MEMORY,
  a channel's MEMBERS) draw one `components::list_row` row per thing: its
  status glyph, its name and its details on the right. A click opens it,
  the wheel scrolls the list and a right click opens the row's menu.
- **Both lines** of every list item (CHANNELS, PROJECTS, AGENTS, FLOWS,
  ARCHIVE, MEMBERS, BENCH, HISTORY, QUEUE, INTEGRATIONS, the to-do
  drawer, the queued-messages panel, TASKS and the file lists) are in
  the content face and read in the two tiers: the name in
  `list_primary` (`components::cell_style`), the line under it in
  `list_secondary` (`components::detail_row`). A name keeps a color of
  its own meaning only for a failure (`error`) or the accent. Meta beside them stays on the
  terminal face in `muted`: the time at the right edge, a count, an id,
  and the qualifier after a name. Selected rows draw the words and that
  meta in `on_selection` on the slate fill. Hover changes the fill only.
- **TASKS**: rows as on MEMBERS. A day, a plan and an earlier round are
  one row each; a day's heading is the foldable `ListHeading`, and a
  click on it folds the day to its heading or opens it; a task, a to-do and an item take two or more: its mark (the
  shared status dot: `●` pending in `muted`, the aura while a task runs
  and `◐` in `success` while a to-do does, `●` done in `success` only
  when proved done, `●` failed in `error`, `○` in `muted` for a failure
  a newer task made up for; then a `muted` `–` closed, settled with
  nothing to prove it done, and a `muted` `⊘` cancelled), its whole
  title in `list_primary`, wrapped under itself (see **Two Tiers**), a
  task's last move at the right of its first row; then, in
  `list_secondary` under the title, who does it and how it stands
  (`RUS200 · working`, `FEN6 · done`, `closed`, `cancelled`,
  `failed: <why>`). The item under
  the pointer, and the item whose menu is open, fill all their rows.
  Tasks list newest first by their last update. A click on any of its
  rows opens the agent the row was given to.
- **A channel's HISTORY** (its tabs: MEMBERS, QUEUE, TASKS, INFO,
  HISTORY) lists every message the user sent in the channel and every
  merge that landed in its queue, newest first: those posted to members, those typed to the coordinator
  (read from its chat; a message sent to both is listed once) and its
  `/plan` requests, which the channel's chat never shows. It is drawn
  like MEMBERS, under a day heading for each day messages were sent on
  (see **Channel panel day headings**), and nothing is bold. Each message
  takes two rows: a `list_row` with the neutral agent dot (`●` in
  `muted`, see **The agent dot**) in the icon column, never an arrow,
  and the message on one line in `list_primary`, line breaks
  folded into spaces; then MEMBERS' second row
  (`components::detail_row`), in `list_secondary` under the text: its local time
  (`20:31` today, `11-27 20:31` before) and where it went
  (`· to members`, `· to the coordinator`, `· plan · RUS3`, the code
  of the member planning it). A message over 80 characters shows its
  one-line model summary once it comes, until then the message cut at a
  word with `…`. The pointer lights the item as a `list_row` does. A
  click jumps the chat back to the message: it scrolls so the message
  starts a row below the top and flashes it: the whole message (its
  name, time, text and step lines) on the accent with dark ink, the
  text selection's colours (`colors.text_selection()`), for
  `JUMP_FLASH`, a split second. The desktop holds the flash for one
  `FOLD` and fades it back to the message's own look over another; a
  terminal can't fade cells, so it shows the flash whole and clears it
  at `JUMP_FLASH`. Images keep their colours, and a click while it
  flashes starts it over. A `/plan` request opens its planner's
  own chat instead, jumped and flashed the same way, or says the planner has
  left. A landed merge takes the same two rows with `StatusDot::Ok` (`●`
  in `success`) in the icon column, `Landed <branch>` on the first and
  `20:31 · merged into main · RUS3` (its target and the agent that pushed
  it) on the second, dated by when it finished; a click opens the entry
  in full, as QUEUE does. The wheel scrolls the list only.
- **Info bodies** (POLICIES, HOST, a channel's INFO, a QUEUE entry's
  detail, the RECORD and PROCESS views, a project's info box) describe one thing as
  a document built with `components::Info`. The whole document scrolls
  with the wheel, a line a notch; one shown over the chat (the RECORD and
  PROCESS views) also with ↑↓, PgUp/PgDn and Home/End. Its plain color is
  `list_primary` in a side panel (`Info::side_panel()`) and `text` where
  it opens in place of the chat or over it (the RECORD and PROCESS views,
  a project's info box).
- **A channel's INFO** is sections only, each under the foldable list
  heading MEMBERS' ACTIVE has (`components::ListHeading`): its chevron
  in the icon column, its name in capitals where the items' names start,
  a blank row between sections. Its top is `CHANNEL` with the `#slug`,
  the title and the description on lines under the heading's name, as
  COORDINATOR (its one agent), PROJECT and AGENTS RUN have theirs. It
  lists no members: the MEMBERS tab does. An agent is a one-row item with the agent dot
  and its code at the right. A click on a heading folds its section or
  opens it; each channel remembers which are folded, and all start
  open. Nothing on it is bold.
  - **The repo link** (RUS482): a project whose checkout's `origin` is
    on GitHub ends PROJECT with a line holding the repo's `owner/name`
    (`ChannelProjectView::github`, read by the app from git's own files)
    as a link: `list_primary`, underlined under the pointer, as HOST's
    links. At the row's right end is a small icon-only button,
    `Icon::Launch` (`↗` in a terminal), the size of the headings' copy
    buttons and in their column, so its glyph sits under the `⧉`; it
    takes the button hover. A click on the link or the arrow opens
    `https://github.com/owner/name` in the browser, and both show a
    hand. The row is left out, never shown broken, when there is no
    project, the project has no folder, the folder is in no repo, the
    repo has no `origin`, `origin` is not on github.com, or the slug is
    not a plain `owner/name`; only the slug reaches the UI, so a token
    in a remote URL never shows. A row too narrow to keep 8 columns of
    the name drops the arrow and keeps the link.
- **Channel panel day headings**: QUEUE, HISTORY and MEMBERS' ARCHIVED
  list their items under a heading for the local day each was queued
  on (QUEUE), was sent on or was archived on, newest first, read as `Today`, `Yesterday`, then
  the date in full (`Wednesday, September 16 2026`), and `Earlier` for
  no known time. It is the same foldable `ListHeading`, one row, with
  no blank row under it or after a day's last item. A click folds the day to its heading
  or opens it; each channel remembers its folded days, and all start
  open. The agents panel's ARCHIVE heads its days with the same one-row
  heading, folded by a click; its folded days are kept while another
  app is in front.
- **The agent dot**: every agent row of the channel panel (MEMBERS, its
  archived members, INFO) starts with a `StatusDot` in its icon column:
  `●` in `error` once its work failed, `◐` in `success` while it
  works or starts (MEMBERS shows the spinner there instead), else the
  neutral `●` in `muted`. A member over folded subagents shows its
  chevron there, and a subagent the line from the member that spawned
  it.
- **A channel's QUEUE** lists every merge newest queued first, under
  day headings (see **Channel panel day headings**), the first day's on
  the body's first row.
  Decided (RUS387): within each day, entries are sorted by when they
  were queued, newest first, the higher id first on a tie, so the
  newest entry is always on top. Waiting, testing, landed and failed
  entries all keep the place their queue time gives them: nothing moves
  when a batch splits, an entry is retried at a smaller size, starts or
  lands; only a new entry comes in, on top. The hub sends the list so,
  and the app sorts each queue it is sent the same way, so a hub of an
  older build reads stable too. The list had been sorted by last change,
  which every claim, split and landing bumps; that is why a split
  batch's entries jumped. IN FLIGHT lists what runs next in its own
  order: the running merges, then the line in the order the queue runs
  it (`run_order`: queued, not parked, not of a branch waiting out its
  failures, in the queue's order), each `#N in line`, then the ones out
  of the line. An entry's `waits behind` text, its place and its
  `starts in` estimate all come from that one order, so they agree with
  each other and with what the queue claims next. The coordinator's
  `queue_status` tool keeps listing by last change, as its `since`
  filter means "changed since". One `Merges into main` row is docked on the
  panel's last row, under IN FLIGHT when merges are in flight.
  Decided: the row is the queue's own section and carries its state and
  actions.
  - **The row** is a shared `ListItem`, a list row's face, inset and icon
    column, its name in the entries' title column. `Merges into` is the
    list's first tier and the branch (`main`) its secondary text,
    `list_secondary`. Its muted detail says
    `held by <who>` while the queue is held, then why the target is
    broken, joined with ` · ` and cut with `…`.
  - **Broken:** when the queue found the target failing its own checks,
    the icon column holds `StatusDot::Failed` (red `●`) and `broken` in
    `error` stands before the buttons. In a panel too narrow for it,
    `broken` gives way to the name and the red dot alone says so; the
    entry's detail has `BROKEN` and the reason in full.
  - **Buttons** at its right end, flush with the border, small icon-only
    `Button`s (the desktop draws each as the `icon_button_side` square):
    `Icon::Pause` (`⏸`) holds the queue, `Icon::Play` (`▶`) resumes a
    held one, and `Icon::TrashCan` (`⌫`), shown only while there are
    finished merges, clears the history (it asks `y` to confirm). Each
    is a QUEUE link on its own columns, lit under the pointer.
  - **Docked:** the row sits on the body's last row under a `─` rule
    in the panel's border color (`chrome::render_divider`), as IN FLIGHT
    does, and is a one-row list of its own (`target::dock`): the desktop
    paints it as a list row between the rule and the bottom border.
  - **Empty:** with no merge the last clear (`History cleared by …`,
    shown only here) and where merges come from are one plain list on
    top, muted in the names' column, over the docked row. Without a
    known target, the note alone.
  The merges are under day headings. Each merge is one list item of four
  rows (`QUEUE_ROWS`), drawn like MEMBERS:
  - **Row 1** is a `list_row`: the shared `StatusDot` in the icon
    column (`Waiting` queued, `Busy` testing, alone or in a batch,
    `Ok` landed, `Failed` failed, hollow `Off` parked or superseded),
    the title in `list_primary` (the branch's last segment; the view has
    no PR title), and at the right end, against the row's inset, the
    code of the agent that pushed it (`RUS376`; a local agent's name,
    `rust-engineer #376`, reads as its code). The code is the chat's
    agent link when the app can open that agent: `muted` at rest,
    underlined in the accent while the pointer is on it, and a click
    opens the agent in the main panel; one the app can't open stays
    plain, as the queue gave it.
  - **Rows 2 to 4** are `detail_row`s in `list_secondary` under the title: the
    branch, underlined under the pointer, a click opening the entry's
    details in a modal (see **Entry details**), with the arrow at its
    right end; the state and its timing through `components::relative_time`
    (`queued 3 minutes ago`, `parked · queued …`, `testing · 2 min` from
    when it last started, `testing in batch of 3 · 2 min` while several
    run, `landed 5 minutes ago · merge b9905703`, `failed … · attempt
    2`); then, for a failed or parked merge, why, cut with `…` (its
    first failing test, else what happened), else `PR #12` as a link
    (underlined under the pointer, a click opens the PR) with `on
    GitHub` for one the scan found and `overlaps 2`.
  - **The arrow** (RUS387): a small square icon button, `Icon::Launch`
    (Carbon's `arrow--up-right`, a bare arrow with no box around it,
    `↗` in a terminal), at the right end of row 2
    against the row's inset. It opens the entry's PR in the browser, else
    its branch on GitHub (`https://github.com/owner/repo/tree/<branch>`),
    and is left out with neither. It takes the button hover. A row too
    narrow to keep the branch eight columns drops it.
  - **Entry details** (RUS387): the modal a click on the branch opens,
    the app's standard dialog (`Dialog::MergeEntry`, the model picker's
    box): `STANDARD_WIDTH`, centred, titled `MERGE Q1023`, a close
    button on its border, closed by Esc, the button or a press off it,
    as every dialog, scrolling by the wheel
    and the arrows. It shows as wrapped text, nothing cut: the full
    branch, the agent's code (the chat's agent link: a click closes the
    modal and opens the agent), the state and id, when it was queued,
    started and finished, the runner, the PR number, the commit it
    landed as, the head it was pushed at, its batch while it runs in
    one, its attempts, what it waits behind, and for a failure the
    reason, the failing tests and their output. Then its buttons: the
    same arrow as `↗ Open PR` or `↗ Open branch`, and for a testing
    entry `Live run`, which closes the modal and opens the entry panel
    over the chat on it (`open_merge_entry`: its LIVE section and its
    run's output), the live run view RUS388 keeps: the modal links to
    it, it doesn't draw a second one. A drag over its text selects it and copies it.
    A click elsewhere on the entry still opens the entry panel over the
    chat, and the right-click menu is as before.
  - **Lit:** the pointer fills all four rows, as MEMBERS fills its two.
    Nothing else changes on a lit entry: no actions cover the code. A
    narrow row drops the code.
  - **Actions** by state: a failed merge can be requeued; a waiting one
    prioritized (run next) or cancelled, and a parked one unparked too;
    a running or merged one has none. They are the entry's right-click
    menu (the app's one context menu), with Open agent and Open PR page
    after them where they apply, and buttons in its detail. Each sends
    one `QueueAction` and opens no page; the row shows what the next
    `MergeQueueView` says. The entry stays lit while its menu is open.
  - **The wheel** scrolls an entry a notch. No key works the list or
    opens the menu (letters are the input's); once the menu is open its
    keys work as in every menu.
  - **Full bleed:** the list runs from the first row under the top
    border to the rule over the docked sections, with no row kept blank
    at either end, as the chat does. Scrolled to the end its last line
    (`N older merges` when there are some) sits on the row above the
    rule, and the first merge on screen may show only its lower rows.
  - **Under test:** a running merge's icon column is the spinner, `muted`,
    as a working member's is, in place of its dot; IN FLIGHT marks it
    the same until it goes silent, and the to-do drawer's merge row too.
  - **In flight:** IN FLIGHT, docked under the list and over the
    target's row while a merge waits or runs, sits under a `─` rule in the panel's border color
    (`chrome::render_divider`), joined to the side borders as `├`/`┤`
    while the panel's borders are on and kept without them while off.
    With nothing in flight the section and its rule are gone.
  - **Detail:** a click on an entry off its links highlights it and opens
    it over the chat, as a member's row opens that member's chat; QUEUE
    keeps its list beside it. The chat's bar reads `MERGE Q830
    LEXER` with the state by its dot and the close button (`✕`, or
    Esc). The document: BROKEN, its state and sha, its branch, its
    failing tests and their output first, its run as it happens, then
    Agent, Found, Pushed, Queued, Started, Finished, Attempts, Landed,
    PR, Overlaps, what happened and its actions, one link a line, and
    last its run's `OUTPUT`, streamed while it runs. The links work as
    on QUEUE; the pointer on a time shows it in full (`2024-11-27
    20:31:05 +01:00`). A merge that left the queue says so.
  - **Run output:** a run's output, here, in the merge runner's panel
    and in the feed under each step of `LIVE`, reads in two tiers
    (`renderer/run_output`): what matters in `text` (the step, the crate
    compiled, a test and its result, a warning, the check's command up
    to its first flag) and what supports it in secondary terminal text
    (`design::terminal_text`: cargo's verbs, versions, paths, times,
    hashes, flags and `-p` lists). An error, a failed test, a panic, a
    count of failures and `▸ did not land` are `error` whole. Runner
    paths are cut to the path in the repo (`/…/repo-1e3d…/worktree/repos/x`
    reads `repos/x`) and a step's header drops its name said twice
    (`▸ build · bash .aura/queue-check.sh build · 21:29:36`), on screen
    only. The `OUTPUT` heading of a merge over the chat carries a
    labelled copy button (`⧉  Copy`, `✓  Copied`) that copies the output
    as it came, paths in full.
  - The list's last lines, a blank and `N older merges`, count what the
    session has not sent; the last entry coming on screen asks for the next page. The
    tab is drawn again when a time next reads differently, never every
    frame for them. Only the dots have a color, and the agent link under
    the pointer: no text on QUEUE is bold, a failure's reason included.

```text
boxd · aura-re36-3f9c              title     plain
● ready · up 2h 14m                status    the accent

RESOURCES  1 near full             section   plain, then a muted note
  Region    fra                    fact      muted label, value cut with …
  Disk      █████████░ 91%         bar       the accent, the rest faint
  ✓ read_file   on   per tool      marked    only the glyph colored
  `cargo test` commands            item      plain, then a muted detail
● MERGED  a1b2c3d                 marked    a status dot, then a section
  aura/feat-parser                 link      plain, underlined

[ pull changes ]  [ sleep ]       buttons   text, shaded under the pointer;
                                             wrap onto the next row
```

- **Sections**: titled in the plain color, regular weight, flush left, with
  one blank row before each but the first. Everything under a title is
  indented two columns.
- **Facts**: a `muted` label in a ten-column label column, then the
  value, cut with `…`. The RECORD and PROCESS views use fourteen columns
  and wrap long values under themselves. A fact without a value shows a
  `muted` `—`.
- **Values** are plain; ids, hashes and `none` are `muted`; what
  failed is `error`. Only a value that needs attention takes the accent
  (`yolo`, a disk 90% full, a verdict still pending). Section titles,
  labels and the header's info cell never do.

The REPO tab is a list under a one-row strip of filters: `All`, the kinds
of event the repo has, and past a `faint` `│` its branches, tags and
worktrees. Filters are drawn like tabs, and a strip too wide for the
panel is cut around the one picked, with `‹` and `›` where it is cut.
Under `All` the branch's sync comes first, then the uncommitted changes
under a fold arrow, then the timeline, newest first.

```text
 All  Changes  Commits  Pushes │ Branches  Tags
 ↑  main  2 ahead of origin/main         a1b2c3d4
 ▾  Uncommitted changes                   2 files
   M  src/lib.rs                           staged
   ?  notes.txt
 ○  Add the REPO tab  a1b2c3d4 · main          now
 ↑  Pushed 2 commits to origin/main             5m
 ●  Fix the parser  e5f6a7b8                    2h
```

- **Sync**: `↑` `↓` `↕` in `warning` while the branch and its upstream
  are apart, `✓` in the accent when they aren't, `○` with no upstream.
- **Changes**: the status letter in `list_primary` while any of the change is
  unstaged, in the accent once all of it is staged, `error` for a
  conflict and `muted` for untracked files.
- **Events**: glyphs are `muted` but for what is live: a commit not
  pushed yet (`○`, `warning`), a push or pull (`↑`, `↓`), an open PR
  (`↪`) and a merged one (`✓`) take the accent, a reset (`↩`) `warning`.
  Merged and closed PRs, gone branches and notes such as how to sign in
  to GitHub read as settled. The age is on the right in `muted`.

### The Chat Column

```text
┌──────────────────────────────────────────────┐
│                                              │
│  → fix the login bug                         │
│                                              │
│  ▸  Explored 4 files, 2 searches             │
│     2 steps                                  │
│                                              │
│  ⬢  Thinking… 12s                            │
├──────────────────────────────────────────────┤
│  ⬢ Working on 1 active · 1 closed         —  │
│ ◐ Fix the redirect                           │
│   FEN6 · working 4m                          │
│                                              │
│ ▸ Finished to-dos  1                         │
├──────────────────────────────────────────────┤
│  →  Add a follow-up                          │
└──────────────────────────────────────────────┘
 qwen3:4b · 2 calls    ● Ready  💻 local  ◔ 23%
```

- **Thinking preview**: while the model thinks, the last six rows of
  its thought stream in, muted, under `⬢ Thinking…`, and under them a
  `▸ show all thinking` row (faint chevron, muted label). A click opens
  the running thought, the other thoughts of its run of steps and their
  group in the conversation, where they scroll and stream like any
  block, and the row turns into `▾ hide thinking`, which folds them
  back to the preview. While open, the run's next thought starts open.

- **Tool rows**: a group of steps, a lone step, a diff or a boot
  console is set off like a paragraph: one blank row
  (`design::MESSAGE_GAP_ROWS`) from the text before and after it and
  from the turn's footer, and, when it opens a message, from its
  author's name, where text would sit right under the name. Its
  chevron starts on the text's left edge and its label one blank past
  the chevron, `ICON_COLUMNS` plus `ICON_GAP` in, as a list row's name
  sits past its icon: `▸  Used 2 tools`. A running step's spinner takes
  the same columns, so the label stays put when it finishes. A group's
  steps, its `5 steps` and an open step's `│` rule hang under the
  summary's label.

- **Context ring**: how full the agent's context window is ends the
  footer, two columns past the placement switch: a ring that fills
  clockwise by quarters (`○` up to 12%, `◔` to 37%, `◑` to 62%, `◕` to
  87%, then `●`) and the share, `◔ 25%`. With no window known it is the
  tokens alone (`50.0k`); under `gate` it is left out. It takes the
  share's colour: `muted`, `warning` from 75%, `error` from 90%, on
  `surface_hover` while the pointer is on it. It stays there whichever
  chat tab is shown. A footer too narrow to keep eight columns beside it
  goes without it; the placement switch gives way first.
- **Context card**: the pointer on the ring opens a card above it,
  right-aligned with it and standing on the row above the footer, over
  the input box, in the hover cards' popup (the member and channel
  cards' frame, `components::render_popup`). Its first line is the
  heading, `CONTEXT` in `text` and the panel's meta (`◔ 25% of 200k`)
  in `muted`; then, after a blank line, every line of the CONTEXT
  panel's body from the panel's own code, so the two never differ;
  then, after a blank line, `Click to open` in `muted`, as the popup
  has no border title or hint. It is as wide as the panel's body where
  the Chat column has room, narrower in a narrow one, and as tall as its
  lines where the column above the ring has room; past that its lines,
  heading and hint included, scroll under the wheel, with the popup's
  `┃` thumb in `muted` in the blank column inside its right border
  (`components::render_popup_scrolled`). With no room for a line there
  is no card. It stays open while the pointer is on the ring or the
  card; a press on the card opens the panel, and nothing under it hears
  the pointer. The menus and modals draw over it.

```text
         ╭────────────────────────────────────────────────────────╮
         │ CONTEXT  ◔ 25% of 200k                                 │
         │                                                        │
         │ USED  50.0k of 200k tokens, as the model counted them  │
         │   ██▓██████████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░  │
         │                                                        │
         │ PARTS  measured from their text; messages are the rest │
         │   █ System prompt      3.0k    1.5%                    │
         │   █ Messages          37.5k   18.7%                    │
         │   ░ Free space         150k   75.0%                    │
         │                                                        │
         │ Click to open                                          │
         ╰────────────────────────────────────────────────────────╯
                                    ● Ready  💻 local  ◔ 25%
```

- **CONTEXT panel**: a click on the ring, or `/context`, opens the
  panel, a modal whose meta line repeats the ring and share (`◔ 25% of
  200k`). The panel has three sections:
  - **USED**: the model's own count of the last call, with a stacked bar
    as wide as the body.
  - **PARTS**: one row per part with any tokens: system prompt, tools,
    MCP tools, subagents, skills, messages, free space. Each row is the
    part's glyph in its colour, its name, its tokens and its share of
    the window in `muted`. The bar draws each part's share in the same
    glyph and colour. There are fewer colours than parts, so parts of
    one colour differ by glyph: messages `█` and subagents `▓` in the
    accent; tools `█`, MCP tools `▓` and skills `▒` in `text`; the
    system prompt `█` and memory `▓` in `muted`; free space `░` in
    `faint`.
  - **PROJECT INSTRUCTIONS**: the instruction files, when known.

  Before any call has been counted, USED is the loop's estimate, and it
  says so. `/context text` writes the old report into the chat.

- **Side padding** (`renderer/chat_panel/text_area.rs`): the
  conversation's text column is the body less two columns a side (one
  below 40 columns), at most 110 columns wide, then 17% narrower
  (rounded to a column) and centered, so the blank space on either side
  matches; then the avatars' gutter, 6 columns, comes off its left
  unless that leaves under 30. It starts a row below the border. Inside
  the column: a header's name and the text under it sit on the
  column's first cell; prose, list markers and a code box's
  left border sit on the column's first cell, and the code's text two
  cells in; a group of steps' arrow sits two cells in.
  A channel's chat (the open channel's coordinator on screen) is not
  capped or centered: its column is the body's full width less 3
  columns a side, three times the to-do drawer's `ROW_INSET` (1 a side
  below 40 columns), then the avatars' gutter as above. The desktop
  paints its chat in the same column.
- **Edge gaps**: the top keeps a gap, the same blank row that parts two
  messages, as part of what scrolls: scrolled to the top, a blank row
  heads the body and the first message starts on its second row;
  scrolled down, text runs right up to the header's edge and is cut
  there. The bottom is full bleed: no margin is kept over the input or
  the to-do drawer, so scrolled up the text runs right down to the line
  and is cut there.
- **Runway**: the chat's end has a runway of blank rows under it, part
  of what scrolls: half the body (`RUNWAY_SHARE`), or more when that
  puts the user's latest message at the top of the view, its frame on
  the body's second row. Scrolled all the way down, then, a large gap
  shows under the last line, and in a short exchange the latest message
  heads the view. `↓ N lines below` counts only the rows of text under
  the view, never the runway. It sits at the right end of the chat's
  bottom line, and a list docked under the chat (the to-do drawer, the
  queue) keeps its header, `+N more` and its buttons on the row under
  it, never on the line: a front end painting the list at a taller
  pitch starts it under that row, rather than on the stroke, whether
  or not the label shows, so a clear gap parts the label from the
  header and the label coming or going moves neither the list nor its
  rows. A
  conversation shorter than the body
  starts a gap under its top. The TERMINAL tab keeps no runway: its
  output runs flush from its top down to its prompt, as a shell's
  (`app/runway.rs`). A merge's run output over the chat (a QUEUE merge
  in full, the merge runner's panel) ends on the same runway, half its
  body, so following it the newest line sits where the chat's does;
  its footer counts only lines of text.
- **Sending**: sending a message scrolls the chat to its end, even when
  it was scrolled up, so the runway brings the message to the top once
  it shows, where the first message sits scrolled to the top and a
  HISTORY jump puts a message; a message waiting for a busy agent, or
  routed to channel members, comes to the top the same way. The reply
  streams in below it into the runway, which shrinks row for row, so
  the view stays still. Once the reply's end reaches half the body, the
  chat follows its end there as it always does, moved on by only the
  rows that came in, so nothing jumps. Scrolled up, the view stays where
  it was put. Opening or switching chats and messages that come in
  without a send follow the end as before.
- **Terminal**: the TERMINAL tab is a terminal in the Chat body, with no
  input box under the panel. Each command shows as the shell
  prompt and the command, its output under it, then the prompt where the
  next command is typed, highlighted as a command, on the row after the
  last line, lined up with the output. Once the output fills the body it
  scrolls up and the prompt keeps the body's last rows. No stop button
  shows in the terminal, even while a command runs: the prompt takes the
  whole row, Ctrl+T stops the command and Ctrl+C cancels. The stop
  button is the CHAT tab's only. A view over the chat brings the input
  box back for as long as it covers the terminal.
- **Minimized input**: SWARM and the panels of the programmed agents
  (the merge runner's, the supervisor's) keep the input box away as the
  TERMINAL tab does, with no prompt in its place: the chat panel runs
  down to the footer, and the footer with its status line stays. The
  desktop slides the box down behind the bottom border and back on the
  fold motion, as for TERMINAL. On SWARM, Esc goes back to CHAT and the
  box; a typed character or a paste brings the box back and goes into
  it; Enter, Backspace and Delete bring it back and leave the draft as
  it was; the other input keys do nothing, and PageUp/PageDown scroll
  the tree. SWARM opens minimized every time, as TERMINAL does. A
  programmed agent's panel takes the keys as any view over the chat;
  Esc, its close button or another agent on screen brings the box back.
  A prompt waiting for an answer (a login, a key) keeps the box.

```text
│  [u@h aura]$ echo hi                         │
│  hi                                          │
│  [u@h aura]$ ls█                             │
│                                              │
└──────────────────────────────────────────────┘
```
- **Loading chat**: while a chat waits for its history, on a switch or
  at startup, local or cloud, the body is blank for the first 150 ms
  (`LOADING_DELAY`), so a quick load never flickers. After that its first
  row is a `muted` spinner and `Loading…`. From 1 s
  (`LOADING_CLEAR_AFTER`) the row says what the chat waits for, in
  `text`, with a `muted` ` · 3s` elapsed time after it:
  `Reconnecting to cloud machine…` or `Starting cloud machine…` (with
  ` · <step>` when the agent's row has one), `Restoring after restart…`
  until the session's startup is done, else `Loading chat history…`. The
  terminal tab shows the same row above its prompt. The input keeps
  taking keys meanwhile.
- **Empty chat**: a loaded chat with nothing in it says
  `No messages yet. Type below to start.` in `muted` on its first row,
  except while a turn runs (its working line shows) and in a channel,
  which shows its welcome instead. An empty terminal tab's prompt is its
  own first row.
- **Empty channel**: a channel's own chat with no post and no message
  shows its slug as a banner, a blank row, then its coordinator's
  welcome, flush with where the conversation starts:

  ```text
  │   ______     ______     _____     ______       │
  │  /\___  \   /\  __ \   /\  __-.  /\  ___\      │
  │  \/_/  /__  \ \ \/\ \  \ \ \/\ \ \ \  __\      │
  │    /\_____\  \ \_____\  \ \____-  \ \_____\    │
  │    \/_____/   \/_____/   \/____/   \/_____/    │
  │                                                │
  │  Welcome to #zode: Ship it.                    │
  │                                                │
  │  I'm COO2, the coordinator. Tell me what you   │
  │  need and I'll hand it to an agent, then       │
  │  report back here.                             │
  │                                                │
  │  Mention a member with @CODE to talk to it     │
  │  directly.                                     │
  ```

  The banner is drawn in `text` and takes the biggest form that fits
  the width and the rows left after the welcome. Widest is the figlet
  "Sub-Zero" style (`renderer/channel_welcome/subzero.rs`): 5 rows of
  plain ASCII strokes, `/\ \` slanting down to a `\/_/` shadow under an
  `_` top bar, each letter 7 to 14 columns with its own trailing blanks
  as figlet's full-width layout spaces them (`zode` takes 42 columns,
  "wilder world" 123). Below that the built-in 3×5 pixel font
  (`font.rs`): large (`██` pixels, 5 rows), small
  (half blocks `▀▄█`, 3 rows), small broken after the slug's hyphens
  (at most 3 lines, a blank row apart), and the plain `#slug`, cut
  with `…`. The welcome is `text` and its last line
  `muted`. Its words are prose, as posts are, so the desktop sets them
  in its proportional face; the banner stays on the grid, where the
  Sub-Zero style's `/ \ _ " . ~ -` are set one to a cell like any
  plain ASCII. It is drawn,
  not posted: the first message replaces it, and a member's own chat
  never shows it.
- **Message rows**: each group of messages from one author opens with
  a header row: an avatar in the gutter left of the text column, 4
  columns by 2 rows, then the
  author's name in `text` and the time in `secondary` (`12:58 PM`,
  dated another day). The messages sit under the name at its left
  edge. Every author gets the row: the user (by the signed-in name, or
  `You`), the agent or coordinator, and any member's post. A group runs
  on while the author stays the same with no quiet over 10 minutes;
  notices never head or break one (**Message row** in
  `docs/design-system.md`). The avatar is the member's **rule trace**:
  the pooled 4 by 4 grid as `▀` half blocks, the upper pixel the
  foreground and the lower the background, in the chat's grays
  (`docs/generative-avatars.md`).

```text
│  ▀▀▀▀  You 12:58 PM                                │
│  ▀▀▀▀  where are we?                               │
│                                                    │
│  ▀▀▀▀  COO2 12:58 PM                               │
│  ▀▀▀▀  Halfway through the release.                │
```

- **User messages**: `foreground` text under the user's header, with
  no prompt and no frame
- **Replies**: `text`, list markers `muted`, inline code as secondary
  terminal text on the code box's gray (see **Inline code**) and
  identifiers as secondary terminal text (see **Identifiers**); each
  line of text is a paragraph, a blank row above it even where the reply
  put no empty line before it
- **Inbox messages**: a message another agent sent (a reply, an
  assignment or a message) is one headline under its sender's header:
  the fold chevron in the icon gray, the sender's code as secondary
  terminal text, the verb and colon `muted` (`replied`, `assigned`,
  `wrote`) and the subject in `text`, wrapped under its first word and
  never cut short. A click opens it: the chevron turns down and the
  body follows as a reply reads, without the lines written for the
  model (**Inbox row** in `docs/design-system.md`)

```text
▸ ENG19 replied: Check the Vercel deploy after the website moved to
  apps/web and the old Next config was dropped
```

- **Identifiers**: agent codes and names, file paths, branch names,
  commit hashes (short and full), queue ids (`q1061`) and PR numbers
  (`#424`) in flowing text are secondary terminal text
  (`design::terminal_text`): the terminal face in `secondary`, as the
  chat's system lines read, with no shade and never the accent. They
  are found by shape (`markdown/identifiers.rs`), which leaves words
  such as `and/or`, `e.g.`, `v1.2.3`, `example.com` or `1234567` as
  prose. The text of a link and table cells stay as written. The face
  is carried by `TERMINAL_MARK` on the cell, cleared before a terminal
  sees it; the desktop keeps those columns monospace (`ProseRow::code`,
  `SpanStyle::code`)
- **Inline code**: backticked code in flowing text is terminal text on
  the code box's gray, `surface` (`design::inline_code`). The terminal
  fills its cells. The desktop chat draws a rounded box that reaches
  4px above the code's capitals and 4px below its baseline at 14pt
  (descenders sit in that room), 2px past each side, all scaled with
  the font size (`theme::inline_code_box`). Message prose lines are
  tall enough that boxes on adjacent lines stay at least a pixel apart
  (`theme::chat_line`: 20px at 14pt, two past the grid's row); headers,
  the input, code blocks and the grid keep the row. This reverses the
  Dec 4 decision (86049b6599) that drew inline code with no shade: the
  user asked for the box back, with more room
- **Code blocks**: a rounded box in `surface`, a row above the code for
  its language and copy button and an empty row as tall below it, so
  the code sits as far from the box's bottom as from its top
- **Fields**: a list item that starts with a short label (`- Path: …`)
  has the label `muted`; blank lines between two such items are not
  drawn, and where the first label of a run of them comes back, a blank
  row sets the next record apart
- **Steps**: markers `faint`, the label `list_primary`, how the call
  went after it `list_secondary` (**Two Tiers**)
- **Step groups**: a run of steps folds under one summary line. A
  finished group shows its summary in `list_primary` and an `N steps`
  row in `list_secondary`. A
  running group shows its summary alone, with the spinner, the latest
  step's number and the time (`⠏ Running 28 commands · step 46 · 3m
  19s`): no numbered steps and no previews of what they thought or
  printed, for a local agent, a cloud one, a spawned one and a turn the
  chat reattached to after a restart. A click on the summary, or
  `Ctrl+O` for every group, opens it as its numbered steps, one header
  row each; the same folds it again. A step's thought or output (a
  running command's live lines included) shows only once that step is
  opened, by a click on it or `Ctrl+O`, which opens every step. A click is remembered per group while the chat is
  open. A cloud machine's boot console (`Waking cloud machine`,
  `Reconnecting…`, `Updating its cloud node`) is a block of its own and
  keeps its own fold.
- **Boot console steps**: each stage is a line: `·` `faint` to come, the
  spinner and its time while it runs, `✓` and how long it took once
  done, `–` with `skipped: <why>` when not needed, `✗` and the reason in
  `failure_color` when it failed. A reconnect lists `Claiming aura node`
  and `Reattaching to its turn`; a node update `Checking its aura
  version`, `Uploading build`, `Checking the build starts`, `Installing
  build`, `Restarting node` and `Claiming node again`. A wait under a
  running step reads `↳ retrying in 5s (attempt 2 of 5) · 1.2s of 5.0s`
  for a reconnect's next try. An upload's line reads `Uploading build
  42% · 12.3 MiB of 29.0 MiB · 4.1 MiB/s`. A step past its usual time
  says `, longer than usual` after its time, in `warning`.
- **Boot progress bar**. Before a plan arrives, sweep a light band across
  the empty bar and omit the percentage. Once the plan is known, use
  solid `█` for completed steps and measured progress within a step,
  with `░` for remaining work. Use the same fraction for fill and percent.
  A named wait shows its elapsed time and limit even in narrow windows.
  After one minute without an update, show the last update's age.
  Unnamed waits show the silence notice after 15 seconds.
- **Live tail**: while a turn runs, the working line flush with the
  reply: `⬢` in `success`, the label `foreground` (a shimmer from
  `muted` while spinners animate), the elapsed time `muted`. The to-do
  list is never part of the conversation.
- **Wheel gestures**: a burst of wheel notches stays with the panel it
  started in (the to-do drawer's rows, the input's text, or a panel)
  until it pauses for 200 ms (`GESTURE_GAP`), even if the layout moves
  under the pointer meanwhile; a notch whose panel no longer scrolls is
  dropped, never given to the panel now under the pointer.
- **List drawers**: the to-do drawer and the queued-messages panel above
  the input share one look (`renderer::list_drawer`): a header row with a
  `faint` mark and a `list_primary` count at the left, `muted` counts after
  ` · `, and at the right a `muted` `+N more` (`foreground` under the
  pointer) while items are left out, then the panel's buttons, one
  blank column (`BUTTON_GAP`) between each two of them; under it
  each item in the two tiers: its text in `list_primary` (or its state's
  own color), one row on the queue and wrapped whole on the to-do
  drawer, then a detail row in `list_secondary` indented under the text.
  The item under the pointer, or the keyboard's, fills all its rows.
  The header, the to-do drawer's "Finished to-dos" and the queue's
  `Show less` are fold rows: under the pointer, anywhere on them, each
  fills with `surface_hover` as every hovered heading does, while the
  button under the pointer lights as well. On the desktop the rows are
  list rows (see **The Desktop Window**): the header and fold rows
  a single-line row tall, each line of an item at the two-line pitch.
  A click on `+N more` expands a drawer, at most 20 rows tall
  (`MAX_LOADED_ROWS`). The to-do drawer then shows `less` in the same
  header cell, a small button centred in the columns `+N more` took
  (`list_drawer::Toggle::Less`), so it is as wide, styled and lit the
  same and nothing beside it moves; a click on it takes the drawer back
  to its first view with `+N more` again, as often as it is clicked.
  The queued-messages panel instead has a `muted` `Show less` row under
  its last item, where the items' text starts (`foreground` under the
  pointer, `list_drawer::show_less_line`), that does the same.
- **Plan row**: while the agent on screen works to a plan with a name,
  a bar sits straight under the Chat body, in the same column of
  borders, above the to-do drawer, the benchmark panel and the queued
  messages, and shows whether or not any of those do: one row for all of
  them, never a copy in each. It takes two rows as an item does: a
  `faint` `▤`, the plan's name in `list_primary` and its progress (`3/5`)
  in `muted` at the right; then `plan`, with where the software factory
  stands when it builds it (`plan · building`), in `list_secondary`.
  Under the pointer both rows take `surface_hover`; a click on either
  opens the plan over the chat. On a short screen it gives up its rows
  after the to-do drawer and before the benchmark and queue panels.
- **Queued panel**: while the agent on screen has queued work, a
  `⏵ N queued` header, then `· N from agents`, `· N notices` and
  `· N commands` when there are any, and its `—`/`+` toggle. Each
  entry's first row is a `faint` `›` and its headline: an inbox
  message's folded summary (`RE36 replied: Parser done`), what a harness
  notice is about (its first line, past the merge queue's `Heads-up`
  opener), the first line of the user's message, or the label of other
  work (`muted`). Its second row, in `list_secondary`, says what it is
  and who sent it: `reply from RE36, Reviewer`, `assignment from …`,
  `message from …`, `notice`, `your message` (` · N lines` when longer),
  or `command`/`work`; a message or notice that waits ahead of the rest
  adds ` · urgent`. `→ Send Now`, `✎` and `✕` show on the first row of
  the entry under the pointer or the keyboard, Send Now's words in
  `list_primary` and the content face, as the headline is; dragging either row
  onto another entry moves the entry, and a drop rail runs down both
  rows, while a drag that stays on the entry's two rows selects their
  text and copies it (**Selecting text**). Up to five
  entries show; a click on `+N more` in the header expands the panel to
  nine, with `Show less` under the last, which brings the five back with
  `+N more` again. Expanded, `+N more` shows the next entries, and the
  wheel over them scrolls whenever some are off screen. Folding the
  panel, another agent's queue, or a queue of five or fewer also brings
  back the first view. A click on an entry's text opens it in full, when
  the button comes up where it went down: its thread
  when the inbox holds it, else its text as a document (Esc closes it).
- **To-do drawer**: while the agent on screen has a to-do item open, in
  a turn and between turns, a drawer sits under the Chat body (under the
  plan row, when there is one) in the same column of borders, above the
  benchmark and queue panels. In an
  open channel it shows the coordinator's list, and opens for a merge
  still open too. Its
  header is `⬢` `faint`, then `Working` in `list_primary` with `on N active`
  `muted` during a turn, or `N active` in `list_primary` when idle, then
  `· N done`, `· N closed` and `· N dropped` in `muted` when
  there are any, and the `—`/`+` toggle at the right, `muted` and `foreground` under
  the pointer. Clicking the header or `/todos` folds it to that one row,
  which then also shows the item in progress. Open, it lists only the
  items still open (pending and in progress), each its text wrapped
  whole (**Two Tiers**), then in `list_secondary` under it the agent it
  was given to and how it does, `FEN6 · working 4m` (or `idle`): its
  code, whether it works, and how long the item has been in progress.
  An item given to no agent says its state. The channel's merges are
  rows of their own, the merge queue's work and not an agent's: `Land
  #424 lexer (q830)` by its status dot, then in `list_secondary` `MQ ·`
  and how it stands: `test 812/2115 · 4m` under test (drawn again each
  second), `#2 in line · ~14 min` or `parked: <why>` waiting, `landed
  9f8e7d6`, `superseded by a later push`, and in `error` `failed:
  <why>` or `no word for 12 min`. A merge follows the item shipped with
  its branch, else the items of its part; in a member's chat, only the
  merges that member pushed. One still waiting or under test counts
  `active` and sits with the open items; one that ended in the last day
  sits under the history, a landing counted `done`, any other end
  `closed`. A click on one (on the release, as an item's) opens the
  merge runner's panel with that run
  on top. Finished items sit under a
  `muted` `▸ Finished to-dos  N` row, a blank row under the items (or
  the plan) so the finished read apart from the open, folded by
  default; a click on it, `Alt+H` or
  `/todos history` opens it (`▾`), listing each with its agent and how
  it ended. There are two end states, never mixed up: **done**, `✓` in
  `success` and `done` (`Done` with no agent), only for an item with
  evidence (its agent reported it finished, with its code pushed to the
  merge queue or nothing to push; its queue entry landed; or the
  coordinator marked it completed in a turn that ended well); and
  **closed**, a `muted` `–` and `closed` (`Closed`), for any other
  finished item: one still open when a later request superseded its
  task, one marked in a turn that failed or was cut off. Closed never
  claims done. An item dropped
  on purpose keeps `⊘` and `cancelled`. Up to ten rows show, starting at the item in
  progress so it stays in view and keeping the history row; a `muted`
  `+N more` in the header, right-aligned before its buttons, counts the
  items left out. A click on it, or `Alt+M`, loads the next 20 items
  still open (`TODO_PAGE`): the drawer then lists them in order from
  where it was, at most 20 rows tall (`MAX_LOADED_ROWS`), and loads the
  next 20 each time the last one loaded scrolls into view. Meanwhile the
  header's `+N more` cell reads `less`, centred in the same columns and
  in the same style (`foreground` under the pointer); a click on it, or
  `Alt+L`, goes back to the first view, the same rows with `+N more`
  again, and it keeps working as items are added or finish. A maximized
  drawer, which loads its items itself, keeps `+N more` and has no
  `less`. The item under the pointer
  fills all its rows with `surface_hover`, as on MEMBERS. The wheel over its rows,
  and `Alt+PgUp`/`Alt+PgDn`, scroll them; only the rows on screen are
  drawn. While its rows scroll the drawer keeps its full height, so
  scrolling never moves its top edge; it changes height only when it is
  folded, opened, maximized or its list grows or shrinks, and never in
  the middle of a wheel gesture over it. Folding the drawer, another agent's list, or a list that fits
  the first view again brings back the first view. Left of the toggle,
  a `muted` `⤢` (`foreground` under the pointer, with a ` Maximize `
  name under it on `surface_hover`) grows the drawer to the chat panel's whole height below
  its header bar, the input still under it; it then shows `⤡` (
  ` Restore `), and it or Esc puts the drawer back to its height.
  Maximized, the drawer loads the next page each time its last loaded
  item comes into view, so scrolling reaches every item. Folding it while
  maximized folds it; opening it again maximizes it again. The desktop
  draws `⤢` and `⤡` as shapes, a diagonal with a head at each end. An opened history
  starts the rows at its own row instead, so its items show however
  many are still open, and the wheel over the drawer's rows scrolls
  them; elsewhere on the chat the wheel scrolls the chat. A click on an item opens the
  agent it was given to, as its MEMBERS row would, when the button comes
  up where it went down; a drag over the drawer's rows selects their
  text instead and opens nothing (**Selecting text**). An item given to no
  agent opens nothing. No key opens an item; on TASKS, a click opens the
  agent a row was given to (a todo's task's agent, else its assignee),
  never the request's. It gives up rows before the queue, the benchmark panel and
  the chat on a short screen. A list with every item closed hides it;
  `/todos` brings it back with its history open.
- **Input box**: as wide as the Chat panel, bordered like it, with a
  `muted` `+` attach button where the prompt goes (`Icon::Add`: `+` in a
  terminal, Carbon's `add` on the desktop) and a `muted` placeholder
  (`Ask anything`, then `Add a follow-up`) where typing starts. The
  button takes two cells, the icon's and the one it spills into; under
  the pointer both take `surface_hover` and the `+` reads in `primary`,
  as the stop button lights. A click asks for files: the desktop's
  picker, or `Attach file: ` on the input line in a terminal or when the
  picker fails. Login prompts replace the `+`. The terminal
  has none: its prompt follows its output (see **Terminal**); SWARM and
  the programmed agents' panels have none either (see **Minimized
  input**). It grows to
  8 rows, then scrolls: the wheel moves the view and leaves the cursor
  where it is, and a key that moves the cursor brings the view back to
  it. ↑/↓ walk the rows; ↑ on a draft's first row only goes to its start
  (history is for a single-row draft). Ctrl+↑/↓ jump to the input's start
  or end. A paste goes in whole, up to 4 MB, with a short notice past
  2,000 characters; a bigger one is refused whole and says so.
- **Footer**: the mode outside agent mode, the approval level, the model,
  its thinking level and the two-letter slug of the account serving the
  model (`CM` for Claude Max, `aura_ui::account_slug`) in `muted`, then
  any alert, then what the agent has used in `muted`, separated by
  `faint` dots: `YOLO · Opus 5.5 · high · CM · 96% cached`. The alerts
  are `API offline` in `error`, once the local API server has reported
  that it is down, and the database's offline line in `warning`; a
  healthy app shows neither. This is the one place the model, thinking
  level and account show: neither the header row nor the desktop's top
  bar repeats them. The status, the placement switch and the context
  ring sit at the right, on the screen's last row. Parts that don't fit
  drop from the right, so the stats go first, then the slug. The model
  is the line's clickable text: under the pointer it lights as the
  placement switch does, a `surface_hover` fill one column past each
  side of the name, which reads in `list_primary` (the button hover),
  and a click opens the model selector, as `/model` does. The approval
  level opens its dropdown; the rest of the line takes no hover. A drag
  over the line selects its text and copies it; a click on its text
  does nothing, and its buttons act on the press.
- **Placement switch**: the footer's right end, two columns before the
  context ring, `💻 local` in `muted` or `☁  cloud` in `primary`, with
  the machine's state when it isn't ready and the owner for another
  user's agent. Local's mark is `Icon::Laptop` (Carbon's `laptop` on the
  desktop), "this machine": never Home's house, which is the dock's Home
  app, nor HOST's `screen`. Both marks take two columns. Under the pointer it lights
  like a button: a `surface_hover` fill one column past each side of the
  label, which reads in `foreground`. It doesn't light while it shows a
  move or on another user's agent. A click opens the standard menu
  above it, "Run on this machine" and "Run in the cloud", with
  `current` in the second gray beside where the agent runs now and the
  other one highlighted. Picking one shows the move at once: a
  `success` `◐` turning a quarter at a time, then `moving to cloud` or
  `bringing back` with the chat's working shimmer. A click while it
  shows a move or on another user's agent opens no menu and says why.
  When the move lands,
  one `success` band crosses the new label. With spinners off, a move
  reads all in `success` and nothing sweeps.

### Plan Documents

```text
│ PLAN Plans that read like a document     2/5 TODOS ✕ │
┌──────────────────────────────────────────────────────┐
│                                                      │
│  Plans that read like a document                     │
│                                                      │
│  created 14:32 · 2h ago  by RUS199 rust-engineer     │
│  asked by COO2 in #aura                              │
│  status building 2/5  machine aura-rus199-12b4       │
│                                                      │
│  Change the guidance the agent gets for writing...   │
│                                                      │
│  TODOS  2/5                                          │
│  ☒ Rewrite the plan-writing bullet                   │
│  ▣ Update the create_plan description                │
│  ────────────────────────────────────────────────    │
│                                                      │
│  Why plans read badly today                          │
│                                                      │
│  The agent writes plans the way it is told to...     │
└ 1-12/80 ─────────────────────────────────────────────┘
```

- A plan opened from the TASKS tab, a `create_plan` or `read_file` step
  in the chat, or the sandbox tree reads as a document over the chat
  panel, never as its source: no frontmatter, no generated-header marker.
- **Title** `text`; **overview** `muted`; the `TODOS` label `muted`
  with its `closed/total`; todos drawn as everywhere else
  (`☒ ▣ ☐`, struck through when cancelled); a `faint` rule; then the body
  set like a reply. The text uses the chat's own column, with the same
  side padding, width limit and centering, so it does not move sideways
  when a plan opens over the chat.
- **Plan header**: under the title, after a blank row, come the plan's
  facts as `label value` pairs. The label is `muted` and the value
  `text`. An id is `muted` and a failed status is `error`. Pairs
  sit two columns apart. Who and when start one group: created,
  updated, by, asked by, assigned. Status, machine, branch, PR, project
  and model start a second group on a row of its own. A pair that does
  not fit moves to the next row whole, and one wider than the column
  has its value cut with `…`. Times read `14:32 · 2h ago`, with the date
  in front when it is not today. A fact with no source is left out, so
  a plan from before these were recorded shows only its status. The
  rows stay on the grid, like the `TODOS` label.
- Flowing text is prose, so the desktop sets it in its proportional face
  with inline code and identifiers in monospace; code blocks, tables and rules stay on
  the grid.
- Opening at a todo scrolls it near the top once. `s` shows the source in
  the file view, on that todo's checklist item.

### Flow Canvas

An open flow fills the chat column with its canvas and the right
column with its panel while FLOWS is in front; the agents panel
stays. Another app in front hides it, as it was, until FLOWS comes
back.

```text
 ╔═ ⚡ schedule ═════════╗        ╭─ ◆ rust-engineer ────╮
 ║ 0 9 * * *            ║        │ ☁  cloud             │
 ║                      ║───────▶│                      │
 ║ ● done               ║        │ ● running            │
 ╚══════════════════════╝        ╰──────────────────────╯
```

- **Nodes** are cards 24 by 5 canvas cells. The ignition has a double
  border in `success`, `⚡` and its trigger's kind, with its setting
  under it. An agent node has a rounded `muted` border, `◆` and its
  permanent agent, and `☁ cloud` or `local` under it. The last row is the
  shared status dot of the run shown, with its word. A hovered node's
  border is `foreground`, a selected one's `primary`.
- **Edges** are right-angled, in `muted` (`primary` when selected), from
  a node's port (its right border's middle row) round the gutter to the
  next node's left border, ending in `▶`.
- **Zoom** in a terminal goes through three levels: the whole card (1),
  a row per node with its mark, name and dot (0.5), and a cell per node,
  its dot (0.25). The desktop window draws the canvas itself, in
  pixels: cards with rounded corners, the ignition's border doubled in
  `success`, connectors a line wide with arrowheads. It zooms smoothly
  between 0.25 and 2, text turning to bars below 0.5, and a dragged
  node follows the pointer between cells until it drops on one.
- **The pointer**: a press on a node selects it and drags it, on its port
  draws an edge to the node it is let go on, on an edge selects it, and
  on nothing pans. Delete removes what is selected (never the ignition),
  arrows pan, Alt+arrows move the selected node a cell, `+` and `-`
  zoom. **The wheel** pans (Shift sideways, Ctrl zooms about the
  pointer) and never selects; the hover waits for the pointer to move.
- **The panel** in the right column is the Flow Panel below. Esc
  goes back to the runs; it never closes the flow, which stays open
  until another is picked or it is deleted.

### Flow Panel

An open flow's right column is a standard side panel: a header bar
of labelled tabs over the tab's body, drawn with the same components
as the agent's and the channel's side panels. Every icon in it is the
kit's (`Icon`); the tabs are labelled and the empty states are words.

```text
│ HISTORY │  NODE   │
 ✓  schedule                2m 05s
    09:00 · succeeded
 ✗  webhook                    12s
    01-02 18:40 · failed
```

- **HISTORY** is shown whenever a flow opens. Each run is a list
  item of two rows: its outcome icon (`Icon::Succeeded`, `Failed`,
  `InProgress`, `Pending` or `Idle`: `RunStatus::icon` in
  `RunStatus::color`, as the canvas draws it) in the icon column, what started it, and how long it took at the right end;
  under it, muted, when it started (`HH:MM` today, `MM-DD HH:MM`
  before) and how it came out. Newest first. The run the canvas shows
  is highlighted, the one under the pointer lit. With no runs it says
  so. The wheel scrolls a run a notch.
- **A run's detail** opens in HISTORY on a click: a small `← History`
  button (`Icon::Back`) back to the runs, then a RUN section (Outcome,
  in `error` when failed, Started with how long ago, Ended or `running`,
  Duration, Started by, the run id muted) and STEPS: each step in the
  order it ran, its outcome icon, agent code and node, and how long it
  took, then `In` and `Out` (an error in `error`) and an `Open chat` link
  to the agent that ran it. Steps not yet sent say `Loading its steps…`.
- **NODE** is the selected node's settings as `Label  value` facts
  under a NODE heading with the node's title. What can be changed is a
  link: an agent's Agent, Model and Timeout (`90s`, `5m`, `1h`, `none`),
  `Edit prompt` under its prompt, and a schedule's cron ask for the new
  value on the input line, filled with the one it has; Enter saves the
  graph, Esc leaves it, a bad answer is said on the canvas. Placement
  flips between cloud and local on a click. The canvas menu's Edit opens
  NODE on its node. A webhook ignition adds a
  WEBHOOK section: while the core's one telling of its secret is at
  hand, its URL and secret, `Shown once: only its hash is kept…` and a
  `Copy secret` button; always a `Regenerate secret` button, which makes
  a new one. With nothing selected it asks for a node to be selected.
- **Following the canvas**: selecting a node shows NODE, and clearing
  the selection shows HISTORY, only when the selection changes; a tab
  picked by hand stays while the pointer moves.

### Interactive Elements

- **Selected item**: `selection` fill, `on_selection` text. No panel
  has the keys, so no list lights a highlight of its own. The agents
  panel's lists light what is on screen (the agent, channel, benchmark
  or flow); the RECORD and side panels light the row whose menu is
  open and the row whose view is open over the chat
- **Hover state**: `surface_hover` fill
- **Right-click menus** are one component (`components::menu`, in
  `aura-ui-widgets`), used by every menu: a bordered box below and right
  of the cell clicked, moved up or left to stay on screen; each row a
  label in `list_primary` and what it adds in `list_secondary`, the
  highlighted row lit across in `surface_hover`; `›` (`Icon::Submenu`,
  Carbon's `chevron--right` on the desktop) ends a row with a submenu,
  which opens beside it. Up and Down wrap, Enter runs, Esc
  closes, a click outside closes. A new menu adds its items to the app's
  `ContextMenu` and never draws a box of its own.
- **Menu sizing** (`components::menu::look`): a menu is a card with
  room to breathe. A row's words keep `PAD` (2 columns, a large
  button's padding) from each side of the frame, a label keeps at least
  `MARK_GAP` (4 columns, the name column's start) before the `›`, and
  the inside of the frame is at least `MIN_WIDTH` (24 columns, 26 with
  the frame), wider when a row needs it. The desktop paints the same
  columns, so its card is as wide. On a screen too narrow for that the
  menu first drops to `TIGHT_PAD` and `TIGHT_MARK_GAP` (1 column each),
  then cuts its labels with `…`, a submenu row keeping its `›` and a
  row's detail cut before its label; it still moves left and up to stay
  on screen, its submenu too.
- **Menu labels never end in `…`**: an item that opens a dialog or asks
  first is still a plain verb (`Edit channel`, `Archive channel`,
  `Rename`, `Delete`, `Connect`, `Force quit`). Users read a trailing
  `…` as text cut short, so in a menu `…` only ever marks a label cut
  because the window is too narrow.
- **List headings** are one component (`components::ListHeading`): a
  plain one is a label in capitals from the icon column (INTEGRATIONS'
  vault sections); a foldable one has its chevron in the icon column
  and its label where names start (MEMBERS' ACTIVE and ARCHIVED, and
  every day heading: ARCHIVE, TASKS, QUEUE, HISTORY). A heading over a
  whole list it folds away ends in how many items the list holds
  (`ListHeading::with_count`): CHANNELS'
  groups (the channels still listed) and MEMBERS' ACTIVE and ARCHIVED.
  The count sits one column in from the right border in secondary
  terminal text (`design::header_fact`), on the heading's fill, as a row's time does; a label too long is cut, never
  the count, and a heading being renamed shows none. Day headings and
  INFO's sections have no count: a day is a date, and an INFO section
  holds a fact or two, not a list. The desktop draws the same count in the same
  columns. The chevron is
  `Icon::FoldOpen` or `Icon::FoldClosed`: `▾` and `▸` in a terminal,
  Carbon's `chevron--down` and `chevron--right` on the desktop. A list
  handed over as a view (`Body::draw_rows`) follows `App::host_icons`
  on its own. On the desktop a heading is as tall as a single-line row
  and its label as big as an item's name, and a one-column mark in an
  item's icon column (an agent's dot, the spinner, `#`, `@`) is centred
  across the two-cell column, as the chevron and the other icons are
  (`StatusIcon::hosted`, `ICON_MARK`), so the chevron lines up with the
  dots and marks under it. A heading may take
  a blank row above or below and fills across on hover.
- **Icons in a terminal** are the plain glyphs. A terminal whose font
  draws IBM Carbon at the icons' private-use codepoints (U+10F000 on)
  can turn on Settings › Appearance › Icons › Carbon icon font (the
  appearance's `icon_font`, off by default, kept in `appearance.json`):
  the UI then writes those codepoints, in the same cells, as the desktop
  does. The desktop draws the icons itself and has no such row.
- **The wheel** scrolls a list's rows and never moves its highlight, so it
  never opens a channel or an agent; clicks do. A list scrolled past its
  highlight stays put until the highlight moves (a click, a menu item,
  the session jumping to another agent), then shows the highlight again;
  typing leaves it where it is. The lists in dialogs (the model
  selector, the folder browser) scroll the same way.
  The hover stays on what it was on while the wheel scrolls rows under
  a still pointer, and so do the hover's underline and tooltip; the
  pointer's next move updates it.
- **Selecting past an edge**: a selection dragged to or past the top or
  bottom of a panel's scrolling rows (the chat, the terminal, a list or
  a document of the Record or side panel) scrolls them that way and
  keeps extending, a row a step per row the pointer is past the edge, up
  to 8, every 40 ms. It stops when the pointer comes back inside, the
  button is let go, or the rows can't scroll further; rows that fit
  never scroll.
- **Selecting text**: a drag selects text, drawn in the text-selection
  colors (`select_cell`), and letting go copies it with the "Copied N
  characters" notice; Ctrl+C or the right-click menu's Copy copies it
  again. It works over the chat, the side and Record panels' text, a
  QUEUE entry's details modal, the to-do drawer's rows, a queued
  message's two rows and the status line under the input. The agents
  panel on the left is navigation and is never selected, and the input's
  own text keeps its editing selection (Ctrl+A, Shift with the arrows).
  Where a row also acts on a click (a to-do item, a merge, a queued
  message, a link, and a side or Record panel's row: a QUEUE merge, a
  record, a file, a trace step), it acts when the button comes up on the
  cell it went down on: a press that moves to another cell is a drag,
  selects, and never fires the click. Buttons, tabs and fold rows (a
  header's toggle, a day heading, `+N more`, `less`, `Show less`, an
  entry's actions) still act on the press. Selecting is only drawn over
  the text: while a drag selects, what was lit under the press stays lit
  and nothing on the rows moves, reflows or changes its face. Held past
  the top or bottom of a panel's rows that overflow, the selection
  scrolls them and keeps scrolling while the pointer stays there; the
  lists docked under the chat (the to-do drawer, the queued messages)
  scroll an entry a step. The wheel over a list scrolls it under its
  selection, which stays on its text. In the queued messages a drag on
  an entry's text only selects, across entries too; an entry moves by
  its drag handle, its icon column (the inset, the dot and the gap after
  it), dragged off its rows.
- **Docked lists fill their rows**: a to-do drawer whose entries don't
  all fit never pads a blank gap under the last one. The next entry
  fills the room left, cut short, and the wheel brings the rest into
  view; a picked view nothing can fill takes only the rows its entries
  do.
- **Dragging to reorder** (PROJECTS' projects and agents, CHANNELS):
  one shared module (`app::reorder`, its marks in
  `components::drop_mark`). A press is a click until the pointer leaves
  its row, then a drag: the item moves live under the pointer, its rows
  lit as if hovered, and the edge it goes to drawn in the accent, an
  underline along the row above it. Held past the list's top or bottom
  the list scrolls, a row per
  row past the edge up to three, every 40 ms, carrying the item on. Esc
  puts the list back as it was and saves nothing. On release the order
  is saved: projects and agents by the session, CHANNELS in the user's
  saved selection (`LastSelection::channel_order`), new channels last. A
  drag never opens or selects anything; a channel opens on a press let
  go on its row. The desktop shows the grabbing pointer while one is
  held. No key reorders a list.
- **Clickable text** (records link, collapsed steps): `muted`
- **Links** in the chat: `muted`, with the ` (url)` after a label, and
  not underlined at rest. The pointer over a link underlines every row of
  it; a click opens web and mail links only. The desktop, which draws
  the chat itself, underlines every line of the link under the pointer
  in the link's own color, as thick and as low as the grid's underlines
  (`chat::hover`). Every link, in the chat, on QUEUE, in a merge's
  detail and on HOST, shows the pointing hand on the desktop
  (`App::hovers_link`). On the grid a link takes its look from
  `design::link_style`, an agent link from `design::agent_link_style`.
  Web addresses in the
  harness's own lines are links too: notices, warnings, errors and longer
  system messages such as `/login`'s sign-in URL. In a notice an
  address over 48 characters shows as its host and path cut short
  (`claude.ai/oauth/authorize…`, **Notice line** in
  `docs/design-system.md`); a click opens the whole address and a right
  click copies it whole (it may be used on another machine). An error's
  address is shown in full, one link on every row it wraps over; the
  rest of the line keeps its color.
- **Agent codes** in the chat's flowing text (`RUS207`, `@FEN6`), and
  agent names with a digit in them (`rust-engineer #401`): links in
  secondary terminal text (**Identifiers**) when they name an agent the
  user can open (listed, archived, or a member of a listed channel),
  plain otherwise, and never links inside longer inline code, code
  blocks and tool output. A backticked code alone (`` `RUS207` ``) is a
  link. The pointer over one underlines it in its own gray (on the
  desktop too) and shows a one-row box under it, shaded as a
  hovered button (`surface_hover`, `foreground`):
  `RUS207 · rust-engineer · working`. A click opens that agent's chat, as
  a TASKS row does; a code two agents share stays plain.

## Code Examples

### Using Theme Colors

```rust
use crate::themes::Theme;

fn render_status(theme: &Theme, is_success: bool) -> Style {
    if is_success {
        Style::default().fg(theme.colors.success)
    } else {
        Style::default().fg(theme.colors.error)
    }
}
```

### Status Indicator Pattern

```rust
let (icon, color) = match status {
    Status::Ok => ("✓", theme.colors.success),
    Status::Error => ("✗", theme.colors.error),
    Status::Waiting => ("◐", theme.colors.warning),
    Status::None => ("·", theme.colors.faint),
};
```

## Do's and Don'ts

### Do

- Use semantic theme colors (`theme.colors.success`, etc.)
- Keep the chrome gray and let status carry the color
- Use `faint` for anything that frames content rather than being content
- Put what a list item is in `list_primary` and what is said about it in
  `list_secondary` (**Two Tiers**)
- Use red sparingly, only for actual errors

### Don't

- Use the accent for a panel border, a tab's fill, a selection, a
  section title, or as a way to emphasize a sentence. Bold is not used
- Use blue. The accent replaces it. Blue in a program's own output, in
  any of its codes (`34`, `94`, 256-color or 24-bit), is drawn as the
  accent, and a blue background as `surface_hover`, where its text still
  reads; other hues in that output stay
- Use arbitrary RGB values not in the palette
- Draw a list or a side panel in `text`. That gray is the chat's
- Use italics outside markdown emphasis
- Use color as the only indicator (add icons too)

## The Desktop Window

`aura-desktop` paints the same cell grid, so it follows this guide. Panel
item lines marked as content are drawn in the proportional face at the
grid size, in the columns they already occupy; prose outside the chat,
in a plan document or an empty channel's welcome, keeps its own size.
The words of a row's badge (plan mode's `(P)`, another user's name,
`zOS`) are marked with the name before them (`components::RowBadge`),
so they follow the name as it is set instead of keeping the columns
after its cells; a shape, such as BENCH's fold chevron, keeps to its
cells.

The native chat (`docs/desktop-native-chat.md`) is the desktop's only
chat: the window always draws the conversation, and the grid's chat it
replaced is gone. It sets its text in the
chat's column as the grid lays it out (`HostedChat::text`): the same
side padding, width limit and centering, so its lines wrap where the
grid's do: in pixels, the column's left edge is its first cell's
(column times the cell width) and its right edge its last cell's. A
group's avatar sits in the gutter left of the column, the author's
rule trace in a rounded `faint` border two prose lines on a side,
beside its header; a code box spans the column with its text and
copy button two cells in; a step's row is painted from the column's
first cell, as the grid's. It keeps the **Edge gaps** and **Runway** rules above in
pixels, a gap a cell tall: scrolled to the top its first block's top is
a gap under the body's top, and its blocks run down to the body's
bottom, cut there; on the end its last block (the working line a gap
under it) ends half the body over the bottom, while a reply streams and
after the window is resized, lifted until the user's latest message is
a gap under the top. The desktop measures that runway itself
(`chat/scroll/mod.rs`), as its blocks are taller or shorter than their
rows.

A side panel's list can be handed to the window as what it shows rather
than as cells: the tab builds a `view::ListView` of the rows on screen
and draws it through `Body::draw_list` (or `Body::draw_rows`, when a
row takes two lines or the list scrolls by item). A row is an item (its
icon, name, detail, a marker after its name, what ends the row, a time,
a step number or a code, its cloud, a button left of that end while the
pointer is on the row, the row under its name, its tree lines in a list
drawn as a tree, as ARCHIVE's and PROJECTS' are, a title wrapped over
the rows it takes, as TASKS wraps one, struck through when the work was
cancelled, and whether it is selected or hovered), a heading, as
ARCHIVE heads each day and a channel's MEMBERS heads ACTIVE and
ARCHIVED, each on one row, a blank row, a mail row, as INBOX draws a
thread or a message,
lines already laid out, as QUEUE draws an entry and REPO its filter
strip, or a kernel record in KERNEL's columns. The view also says what
the list says while it has nothing to list, its search row
(`SearchField`, the left panel's first row, whose caret is the
terminal's cursor and in the desktop the chat input's blinking bar, never
a lit cell: `SearchField::caret_column`), the item pinned under it
(INTEGRATIONS' "› Vault") and where a dragged item would land. The terminal
draws the view with the list widgets; the desktop
(`App::set_host_panels`) gets the same views from `App::pane_views` and
paints them itself:
CHANNELS, PROJECTS, AGENTS, ARCHIVE, INTEGRATIONS, FLOWS and BENCH
on the left, KERNEL, MEMBERS and INBOX in the Kernel panel, a channel's
MEMBERS, HISTORY, MEMORY and QUEUE, and SANDBOX, REPO, PROCESSES, TASKS
and TRACE below it.
The terminal still draws the cells. The desktop leaves a hosted panel's
rows blank and takes the pointer and a copy from the view
(`App::panel_target_at`, `App::panel_press`, `App::panel_wheel`); the
pinned row and what is drawn over the list, a menu or a notice, still
come from the grid, and a fold chevron turning after a click turns in
the list's own row. A wheel over a panel keeps the fraction of a row
and scrolls whole rows. A new list tab builds a view the same way, so
both front ends show one list.

A tab that describes one thing hands over its info document the same
way: POLICIES in the Kernel panel, HOST, a channel's INFO and QUEUE
(the lines above its list, an empty queue and an entry's detail) keep what
they asked `Info` to show, block by block (`components::InfoDoc`: a
section, a fact and how its value reads, a bar, a link, the buttons and
which one is under the pointer), and draw it through `Body::draw_doc`.
The terminal draws the document's lines; the desktop paints the same
document from its view (`view::DocView`), each line a single-line list
row tall at the list pitch (`Body::document`), so a document's section
headers and lines are as tall as every list's rows, as a channel's INFO
(a list of the standard headings and rows) is. What is drawn over it,
such as the channel's menu, still comes from the grid. Only REPO's filter
strip keeps the grid's own row height (`App::flat_band`).

The window's top bar is its title bar, and it outlines nothing: `AURA`
in `foreground`, the window tabs (the front one filled with `selection`)
and `+`, the name of what the front tab shows in the middle, and at the
right end the hamburger that hides or shows the right column, and the
minimize, maximize and power boxes. The model, its thinking level and
the account's slug are not in the bar: the footer under the input shows
them (see **Footer**). The box under the pointer fills with
`surface_hover`, and a window tab whose agent works has a bar of the
status accent along its bottom. The grid has no header row then
(`App::set_host_chrome`) and sits centered down the room under the bar:
the panels' tops are as far from the bar as the footer is from the
window's bottom edge. The left panel and the right column end level
with the input box, as in a terminal, so the footer lane under them
holds the dock's icons under the left panel, the footer under the Chat
column, and a notice under the right column. The window paints the dock's
icons over the cells the grid leaves for them (`App::dock_chrome`) and
takes their clicks through the same cells.

The hamburger is one switch for the whole window: every section of the
left panel (CHANNELS, PROJECTS, AGENTS, FLOWS and the rest), Profile
and Settings, and every window tab share whether the right column is
open (`App::side_column_open`). A press slides the column out or back
over 150 ms, easing out, the timing of the tab swipe and the fold
chevrons (`TAB_SWIPE`, `swipe_progress`), on the frame clock: the column
keeps to the right edge and narrows or widens, the main panel takes or
gives back its room, and the left column stays put. A column narrower
than three cells mid-slide is not drawn. The layout changes only on the
frames the slide is drawn on (a front end keeps drawing while
`App::side_sliding`), and each of those frames records where the panels
are, so a press during or after the slide lands on what is drawn. A
terminal draws the same slide at its frame pace. A press during the
slide turns it back from where it is. Only the hamburger slides:
switching sections or apps, `/record`, `/files`, `/inbox`, `/members`,
`/policies` and `/repo` opening a closed column, and restoring an
expanded chat show the column at once. Profile, Settings and a section
with nothing open have no right column, so there the press only flips
the switch, leaving the layout and an expanded chat as they are, and
the next place with a column shows it that way.

A panel's side border is a line down the middle of its cells, so the
window runs the fill of the cells beside a border on to its line: a
hovered or selected row spans its panel from line to line, beside the
scrollbar too, and its text stays where its cells are.

The panels' title bars outline their boxes in `faint`, and a shown
tab's in the accent, which swipes stroke by stroke to the next tab shown
(see Tabs under Panel Headers); the box under the pointer lights up. The window
draws `⬢ ☐ ☒ ▣` itself, since Geist
Mono has no glyphs for them, and HOST's `🖥` as a square box left of the
`*` box with a screen on a stand centered in it, across and down, and
BENCH's `🔧` as a square box at the agents bar's end with an upright
open-end wrench centered in it, and INTEGRATIONS' `🔌` as the same box
just left of it with an upright plug (two prongs, a body and a cord),
and ARCHIVE's `📦` as the same box left of that with an archive box (a
lid over a narrower body, a handle slot across its front). Each icon is
Carbon's (`screen`, `tools`, `plug`, `archive`), centred in its box.

The context ring ends the footer, past the placement switch. On the
desktop (`App::set_host_rings`) those cells stay blank and the window
draws the ring itself: Cursor's
progress ring, a faint track in the ring's colour with the arc in full
colour over it, clockwise from the top, as tall as the text's capitals.
A terminal shows the quarter glyphs `○ ◔ ◑ ◕ ●` and the share in those
cells. The card above it is the same popup in both, the CONTEXT panel's
lines, which the window paints with the other popups; the wheel over it
scrolls the card, not the chat under it. The pointer leaving the window
ends any hover, so the card closes with it.

Lists get room between their items on the desktop: every item, one row
or two, is half a grid row taller than its rows (`LIST_ITEM_GAP_EM =
0.5` in `aura-desktop/src/theme.rs`, the one setting to tune). A
single-line row (CHANNELS, PROJECTS, AGENTS, ARCHIVE, INTEGRATIONS and
the lists of the side and Kernel panels) is 1.5 rows tall, a two-line
item (a channel's MEMBERS and HISTORY, BENCH, FLOWS) 2.5, each of
its lines 1.25, and a QUEUE entry 4.5, each of its four lines 1.125, so
the gap between any two items is the same. Text stays
centred in its row. A heading (`ListRow::Heading`), a list's search row
(the band's row 0) and the item pinned under a list ("› Vault") are always a single-line row tall, in a
two-line or four-line list too: the list tells the window which of its
drawn rows hold a heading's title and that the row under it is pinned
(`ListBand::heads`, `ListBand::pinned`, through `App::shape_list_band`),
and the window scales the items' lines, the headings and the pinned row
by one factor so together they fill the panel, the pinned row down to
the bottom border's stroke or to the panel's foot when its borders are
off. A list whose first drawn row is a heading leads with it
(`ListBand::lead`): that heading is painted exactly a single-line row
tall, unscaled, and the rest share what is left, so the first heading
of every side-panel tab (MEMBERS' ACTIVE, INFO's CHANNEL, the first
day of QUEUE, TASKS and HISTORY) lands on the same pixels and does not
move when switching tabs. The terminal UI lays every list out through
`App::list_rows` (one row an item, via `Body::list` or `split_pinned`)
or `App::list_items` (several, via `Body::items` or
`split_pinned_items`): the desktop sets a `ListPitch` of its cell height
and that gap, the list draws in the whole items that fit at it, and the
window paints those rows stretched, the panel's borders with them,
mapping the pointer back through them. What is drawn over a list later,
a menu or a notice, is painted where the grid has it, unstretched.
The to-do drawer and the queued-messages panel under the chat are
docked lists at the same pitch (`App::dock_band`,
`list_drawer::DockPitch`): their header, "Finished to-dos" and `Show
less` are single-line rows, their items' lines are at the two-line
pitch, and they keep the footprint their rows cap gives them on the
grid, so at the taller pitch they show fewer lines and `+N more` counts
the rest. QUEUE's IN FLIGHT section keeps the grid's rows: it is a
section docked under a list.

A terminal's rows are whole cells, so lists there keep one cell per row
and no spacer: a blank row under each two-line item would show a third
fewer members, messages or benchmarks, a blank row under each
single-line row would halve the lists (a channel of 200 agents shows
half as many), and either would move every row a click, a page key or a
drag lands on, in panels already tight at 80×24. Only the desktop
draws the extra room, exactly.

A fold arrow is one thin chevron on the desktop, stroked as `✓` is and
as long as the text's capitals are tall: it points right over a folded
row (`▸`) and down over an open one (`▾`), in the lists, the chat's
steps, the drawers, TIME and the GRAPH canvas. A click that folds or
unfolds a row turns its chevron from the one to the other over 150 ms,
easing out; a row folded with keys switches at once. A terminal keeps
the `▸` and `▾` glyphs. The shared list heading's chevron is Carbon's
fold icon instead (`chevron--right`, `chevron--down`, two cells wide like
every icon), and it turns the same way over the same 150 ms: Carbon's
down chevron is its right one turned a quarter, so each frame draws the
right one turned part way (`shapes::chevron_in`), starting and ending on
the two icons.
