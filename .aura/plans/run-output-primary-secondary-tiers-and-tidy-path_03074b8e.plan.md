---
name: 'Run output: primary/secondary tiers and tidy paths'
overview: Show a merge run's output, and the live feed lines, in two tiers (primary `text` and secondary `terminal_text`) with failures in `error`. Shorten runner worktree paths and compact the step headers on screen, and add a Copy button to the OUTPUT heading that copies the raw output.
created_at: 2026-12-04T21:38:24Z
author: 4c3711253935795cce7ae55460151f3651f102e0b9e3bc5a4c9a6513539f3b00
model: claude/claude-opus-5-5
machine: aura-rus403-4c37
todos:
- id: start
  content: git_start_task "run output colours tidy"
  status: pending
- id: paths
  content: 'Add renderer/run_output/paths.rs: short_paths for runner work-folder paths'
  status: pending
- id: classify
  content: 'Add renderer/run_output/mod.rs: shown_text (header compaction), tiers, OutputLook, styled; move status_verb from boot'
  status: pending
- id: unit-tests
  content: Table-driven tests for tiers, short_paths and shown_text in run_output/tests.rs
  status: pending
- id: wrap
  content: lead_rows takes spans; share the span-splitting loop with hang_wrap; update wrap_tests
  status: pending
- id: entry
  content: 'Merge entry panel: RunBody uses OutputLook and shown_text for rows and layout'
  status: pending
- id: runner-feed
  content: Runner panel output_lines and LIVE feed lines use shown_text + styled; Bad stays error
  status: pending
- id: copy
  content: OUTPUT heading Copy button (detail/output_copy.rs, CopyKey::RunOutput, text built on press)
  status: pending
- id: render-test
  content: 'Renderer test: tiers, one-row Compiling line, error line, Copy gives raw text'
  status: pending
- id: docs
  content: STYLEGUIDE Run output bullet, design-system terminal_text row, changelog fragment
  status: pending
- id: checks
  content: fmt, clippy -D warnings, cargo test -p aura-ui-terminal, file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Run output: primary/secondary tiers and tidy paths

Show a merge run's output, and the live feed lines, in two tiers (primary `text` and secondary `terminal_text`) with failures in `error`. Shorten runner worktree paths and compact the step headers on screen, and add a Copy button to the OUTPUT heading that copies the raw output.

## Todos

- [ ] git_start_task "run output colours tidy"
- [ ] Add renderer/run_output/paths.rs: short_paths for runner work-folder paths
- [ ] Add renderer/run_output/mod.rs: shown_text (header compaction), tiers, OutputLook, styled; move status_verb from boot
- [ ] Table-driven tests for tiers, short_paths and shown_text in run_output/tests.rs
- [ ] lead_rows takes spans; share the span-splitting loop with hang_wrap; update wrap_tests
- [ ] Merge entry panel: RunBody uses OutputLook and shown_text for rows and layout
- [ ] Runner panel output_lines and LIVE feed lines use shown_text + styled; Bad stays error
- [ ] OUTPUT heading Copy button (detail/output_copy.rs, CopyKey::RunOutput, text built on press)
- [ ] Renderer test: tiers, one-row Compiling line, error line, Copy gives raw text
- [ ] STYLEGUIDE Run output bullet, design-system terminal_text row, changelog fragment
- [ ] fmt, clippy -D warnings, cargo test -p aura-ui-terminal, file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where the run output is drawn

The view in the screenshot is a merge run's raw log as the app holds it (`RunOutputView` in `aura-ui`). It is drawn in three places, all in `crates/ui/aura-ui-terminal`, which the desktop paints too:

- **The merge entry panel** (`renderer/detail/merge_entry.rs`, with `renderer/detail/source/run.rs`). Its body is drawn straight from the run, one style per line (`RunBody::style`, `muted`) through `wrap::lead_rows`. Row counts are cached per line in `OutputRows` through `output_line_rows`. This panel has the `177-195/195` footer.
- **The merge runner panel** (`renderer/merge_runner/mod.rs`, `output_lines`). Every line is `Line::styled(line, muted)`.
- **The LIVE feed under each step** (`renderer/channel_queue/feed.rs`). Each line is cut to one row and drawn in `muted`, or in `error` when the queue marks it `FeedTone::Bad`.

The `▸ build · build: bash .aura/queue-check.sh build · 21:29:36` header line comes from the queue itself (`aura-exec-merge-queue/src/live.rs`) and is part of the raw log. The log stays as it is. All tidying is done only for display.

## One shared classifier: `renderer/run_output/`

A new module, `renderer/run_output/` (`mod.rs`, `paths.rs`, `tests.rs`), is the only code that decides how an output line reads. Every view above calls it.

- `shown_text(raw) -> Cow<str>` returns the line as shown: runner paths shortened and step headers made compact. It returns the line unchanged (borrowed) when there is nothing to tidy, so caching row counts stays cheap.
- `tiers(shown) -> Vec<(Range<usize>, Tier)>` splits the shown text into `Primary`, `Secondary` and `Failure` pieces. It is pure and tested on its own.
- `styled(shown, look) -> Vec<Span<'static>>` applies an `OutputLook`, a Copy struct of three styles built once from the theme:
  - Primary is `theme.colors.text`, the detail panel's plain tier. The boot console's log uses the same.
  - Secondary is `design::terminal_text(theme, Style::default())`, the `secondary` gray with the terminal mark, as RUS401 uses it.
  - Failure is `theme.colors.error`.

No new colours are added. **Choice:** the primary tier uses `text` rather than the theme's `primary` field (#ffffff). `docs/design-system.md` keeps `primary` for text on a fill and names `text` the panel's first tier. The two differ by one step of white.

The rules apply in order to the shown text. Leading indent stays unstyled.

| Line | Primary | Secondary | Failure |
|---|---|---|---|
| `▸ step · said · 21:29:36` | `▸ step` | ` · said`, ` · time` | the whole line for `▸ did not land` |
| `error:` / `error[E…]:`, `… FAILED`, `test result: FAILED`, nextest `FAIL`/`TIMEOUT`/`SIG…`, `thread '…' panicked at`, `failed:`, any `N failed` with N > 0 | | | the whole line |
| `warning:` / `warning[…]` | the whole line | | |
| `test name ... ok` | the name | `test `, ` ... ok` | |
| nextest `PASS [ 0.01s] (3/9) bin name` | bin and name | the verdict and the `[..]`/`(..)` groups | |
| `test result: ok…`, `running N tests`, `Summary …`, `Starting …` | the whole line | | |
| cargo status (`   Compiling name v0.1.0 (path)`) | the name | the verb, then the version and path | |
| `queue-check: harness: cargo build --lib … -p a -p b` | `harness:` and the words before the first flag | `queue-check: `, the first flag and everything after it | |
| anything else | the text | paths, versions (`v1.2.3`), clock times and hex hashes (7 or more characters) | |

The cargo status rule reuses `status_verb`. It moves from `renderer/boot/mod.rs` into `run_output`, and the boot console imports it from there, so the two views agree on what counts as a status line.

**Compact step headers.** In `▸ build · build: bash … · 21:29:36`, the repeated `build: ` after the step name is dropped. The line becomes `▸ build · bash .aura/queue-check.sh build · 21:29:36`.

**Shortened paths (`paths.rs`).** An absolute path through a queue work folder is shortened to the part that matters. A work folder is a component named `<name>-<16 hex digits>` (`repo.rs::work_name`).

- When the work folder is followed by `worktree` or `worker-N`, the path is cut to what comes after that component. For example, `(/home/boxd/aura-queue/8ca31cee/work/repo-1e3d4a3f4457700b/worktree/repos/aura-harness/crates/exec/aura-exec-merge-queue)` becomes `(repos/aura-harness/crates/exec/aura-exec-merge-queue)`. A path that ends at the worktree itself becomes `.`.
- When the work folder is followed by `cargo-target`, the path is cut to start at `cargo-target/…`.

A path starts after whitespace or one of `( [ ' " \` = , <`, and must start with `/`. Paths inside a repo that merely contain a `worktree` folder are left alone, because the work-folder component must come right before it. Windows paths are left as they are.

## Wiring it into the three views

- **`detail/wrap.rs`.** `lead_rows` takes spans instead of one style. The loop in `hang_wrap` that cuts spans at row starts becomes a shared helper, so both functions split styled lines the same way. `lead_row_count` does not change.
- **`detail/source/run.rs`.** `output_line_rows` counts rows of `shown_text(line)`. `RunBody` carries an `OutputLook` instead of `style`. `lay_out` draws `styled(shown_text(line))`. Counting and drawing use the same shown text, so the cached rows still match what is drawn. Most `Compiling` lines now fit on one row.
- **`detail/merge_entry.rs`.** `run_body` passes `OutputLook::of(theme)`.
- **`merge_runner/mod.rs`.** `output_lines` builds `Line::from(styled(&shown_text(line), look))`.
- **`channel_queue/feed.rs`.** A feed line is shortened first, then cut to the room with `truncate_line`, then styled. A `FeedTone::Bad` line stays entirely in `error`. `tone_style` goes away.

## Keeping the raw text: a Copy button on OUTPUT

A drag selection copies the screen cells, so after this change it copies the shortened text. To keep the full output one click away, the merge entry panel gets a labelled copy button (`⧉ Copy`, then `✓ Copied`) right after its `OUTPUT  full log …` heading.

- The button is drawn on the heading's first row when it fits after the heading text. `QueueDoc::output_from` documents that the heading is the doc's last line.
- The new code goes in `detail/output_copy.rs`, to keep `merge_entry.rs` small. `draw_shown` returns the heading's row and width, and `draw_entry`, which holds `&mut App`, draws the button and records its `CopySpot`.
- A new `CopyKey::RunOutput` is added. Joining up to 20,000 lines every frame would cost too much, so the spot's text is left empty. `press_copy_button` builds the text when pressed, from the open entry's `RunOutputView::shown()` joined with newlines. That is the cleaned output exactly as it came, with no paths shortened. The notice reads `Copied the run's output (N characters)`.
- Hover, the check-mark flash and click routing already work for any `CopySpot` (`app/copy_buttons.rs`, `mouse.rs::press_panel`), in the terminal and on the desktop.

The runner panel shows at most the last 40 lines of a finished run. It keeps its `full log <path>` note and gets no button; each run opens in full in the entry panel, which has one.

## Tests

- `run_output/tests.rs` has table-driven tests of `tiers`: a step header (and `did not land`), `error[E0425]`, `test x ... FAILED`, `test result: ok.` against `FAILED.`, nextest `PASS`/`FAIL`, `Summary … 1 failed` against `0 failed`, a `Compiling` line, the `queue-check:` command with its `-p` list, `warning:`, and a plain line holding a path, a version, a time and a hash. Each case asserts the pieces' text and tier.
- The same file tests `short_paths`: worktree, `worker-2`, `cargo-target`, the worktree itself becoming `.`, two paths on one line, a repo path that contains `worktree/` (left alone), a relative path (left alone), and a line without `/` (returned borrowed). It also tests `shown_text` on the header compaction.
- `detail/wrap_tests.rs` keeps its check that `lead_row_count` equals `lead_rows(..).len()`, now with several spans per line, and checks that the spans keep their styles across rows.
- A renderer test in `renderer/tests/merge_entry_panel.rs` draws an entry whose output has the screenshot's lines. It asserts that the `Compiling` row shows `repos/aura-harness/crates/...` on one row, that the crate name cell is `text` and the version cell `secondary`, and that an `error[` line is `error`. It then clicks the OUTPUT Copy button and asserts `take_copy_text` returns the raw lines with the absolute path.
- The existing tests (`channel_queue_live`, `merge_runner`, `boot/tests.rs`) must still pass. The boot test still covers `status_verb` through `log_spans`.

## Docs and changelog

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md` gets a **Run output** bullet under the queue detail. It covers the tiers, the shortened paths, the compact header and the Copy button.
- `docs/design-system.md` extends the `terminal_text` row to say it also marks supporting detail in a run's output.
- A changelog fragment goes in `repos/aura-harness/changelog.d/<branch-last-part>.md`, named after the branch `git_start_task` makes.

## Checks

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `bash scripts/check_file_size.sh`

If `aura-desktop` compiles against anything that changed, also run `cargo clippy -p aura-desktop --all-targets -- -D warnings`. Then ship with `git_ship`.
