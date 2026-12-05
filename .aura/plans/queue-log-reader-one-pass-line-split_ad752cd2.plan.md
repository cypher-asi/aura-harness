---
name: Queue log reader one-pass line split
overview: Make Reading::read_more in the merge queue's log follower split a chunk into lines in a single linear pass rather than draining each line off the front. Pin the exact line output with tests, and measure before and after on 5,000- and 20,000-line logs.
created_at: 2026-12-04T20:30:47Z
author: 4b92de2514c1abc8408eb54f2e7dc0fe1d32edbcb5706bcccfab47ffa51a35b0
model: claude/claude-opus-5-5
machine: aura-rus398-4b92
todos:
- id: bench
  content: Add ignored log_tail_perf bench (live/log_tail/perf.rs) and record before numbers on the old loop
  status: pending
- id: split
  content: Add take_lines and use it in Reading::read_more, skipping chunks without a newline
  status: pending
- id: tests
  content: Add table, every-chunk-boundary and file-level read_more tests pinning the old lines
  status: pending
- id: measure
  content: Rerun the bench, record after numbers in docs/performance.md
  status: pending
- id: checks
  content: Run fmt, clippy, crate tests and the file size check
  status: pending
- id: ship
  content: Write changelog.d entry, git_ship, report numbers to COO2
  status: pending
---

# Queue log reader one-pass line split

Make Reading::read_more in the merge queue's log follower split a chunk into lines in a single linear pass rather than draining each line off the front. Pin the exact line output with tests, and measure before and after on 5,000- and 20,000-line logs.

## Todos

- [ ] Add ignored log_tail_perf bench (live/log_tail/perf.rs) and record before numbers on the old loop
- [ ] Add take_lines and use it in Reading::read_more, skipping chunks without a newline
- [ ] Add table, every-chunk-boundary and file-level read_more tests pinning the old lines
- [ ] Rerun the bench, record after numbers in docs/performance.md
- [ ] Run fmt, clippy, crate tests and the file size check
- [ ] Write changelog.d entry, git_ship, report numbers to COO2

<!-- end of generated header: edit below -->

## How it works today

`Reading::read_more` in `repos/aura-harness/crates/exec/aura-exec-merge-queue/src/live/log_tail.rs` reads up to 256 KiB (`CHUNK`) of the check log. It appends the chunk, decoded lossily, to `self.partial` and then loops `while let Some(end) = self.partial.find('\n')`. Each time round it drains one line off the front with `self.partial.drain(..=end).collect()`, which shifts everything after that line. A full chunk of short cargo lines (about 3,000 lines of 80 bytes) therefore moves roughly 400 MB per chunk. Each line goes to `Parser::read` after `trim_end_matches(['\n', '\r'])`. Whatever follows the last `\n` stays in `partial` for the next read, and `tail` sends it as a line when the follower stops. RUS388 fixed the same pattern in the UI (q1055). `docs/performance.md` lists this follower under "Not changed".

## The change

A small private function does the splitting, so it can be tested without files:

```rust
/// Hands each whole line of `text` to `each`, without its `\n` and any
/// `\r` before it; the unfinished end stays in `text`.
fn take_lines(text: &mut String, mut each: impl FnMut(&str)) {
    let mut taken = 0;
    for line in text.split_inclusive('\n') {
        let Some(whole) = line.strip_suffix('\n') else { break };
        each(whole.trim_end_matches('\r'));
        taken += line.len();
    }
    // `taken` ends just after a '\n', always a char boundary.
    text.drain(..taken);
}
```

The old code trims every trailing `\n` and `\r` from a line that ends in exactly one `\n`. That is the same as stripping that `\n` and then every trailing `\r`, so the lines come out exactly as before. The remainder moves once per chunk, not once per line.

In `read_more`, the loop becomes a call to `take_lines(&mut self.partial, |line| send(feed, self.parser.read(line, now)))`. The fields are disjoint, so this borrows cleanly. The call is skipped when the new bytes hold no `b'\n'`. Lossy decoding never adds or removes ASCII bytes, so in that case no line could end. The skip also keeps a very long unfinished line from being rescanned on every chunk, which keeps the whole follow linear. Everything else stays as it is: per-chunk lossy decoding (including how a multi-byte character split by a chunk boundary decodes), the shrunken-log reset, `feed.output`, and the final partial line in `tail`.

## Tests that pin the behavior

These go in `live/log_tail/tests.rs`:

- A table test of `take_lines`, checking the lines handed out and the text left over. Cases: an empty string, no newline, a single `\n`, empty lines (`"\n\n"`), LF and CRLF lines, `"a\r\r\n"` giving `a`, a lone `\r` inside a line kept as is, a partial last line, and multi-byte characters.
- A chunk-boundary test. It takes one mixed log (LF, CRLF, empty lines, a partial last line, non-ASCII text) and splits it at every byte position that is a char boundary, including between `\r` and `\n`. Each piece is fed to `take_lines` in turn, the way `read_more` feeds chunks. The lines collected, plus the final remainder, must match a reference copy of the old drain loop kept in the test, and an explicit expected list too.
- A file-level test that writes a log larger than `CHUNK` with CRLF lines and an unterminated last line. It drives `Reading::read_more` until it returns false, then checks the parsed lines that reach the feed. Use `queue-check: note:` lines so every line shows up as a `LiveKind::Line`. This covers a real chunk boundary falling mid-line.

## Measuring before and after

The new ignored bench is `live/log_tail/perf.rs`, wired in with `#[cfg(test)] mod perf;` in `log_tail.rs`. It writes a temp log of N cargo-test-like lines, of the same shape as `merge_entry_perf`'s `run_line`. It then times `Reading::read_more` until it returns false, on a `Feed::new()` with no run, and reports the best of 3 for each size. `AURA_PERF_LINES` sets the sizes (default `5000,20000`). Run it with:

```sh
cargo test --release -p aura-exec-merge-queue --lib log_tail_perf -- --ignored --nocapture
```

The bench goes in and runs on the old loop first to get the "before" numbers, then again after the change. Both sets go in a table in a new "Merge queue log follower" part of `repos/aura-harness/docs/performance.md`. That part replaces the closing "Not changed" paragraph of the live run view section.

## Finishing

- Run `cargo fmt`, `cargo clippy -p aura-exec-merge-queue --all-targets -- -D warnings` and `cargo test -p aura-exec-merge-queue` from `repos/aura-harness`, plus `bash scripts/check_file_size.sh`. `log_tail.rs` stays well under 500 lines.
- Add the changelog entry `repos/aura-harness/changelog.d/queue-log-reader-one-pass-line-split-rus398.md`.
- Build on the current branch `aura/queue-log-reader-one-pass-line-split-rus398` if it is fresh off main, otherwise call `git_start_task`. Then `git_ship`, and report the numbers to COO2.
