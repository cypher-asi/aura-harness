//! A command's output, split into the lines a boot console shows.

use super::{BootReporter, BootStage, MAX_LINE_CHARS};

/// Splits a command's stdout and stderr into reported lines.
#[derive(Debug)]
pub struct OutputLines {
    pub(super) reporter: BootReporter,
    pub(super) stage: BootStage,
    pub(super) stdout: LineSplitter,
    pub(super) stderr: LineSplitter,
}

impl OutputLines {
    /// Take the next chunk of output.
    pub fn chunk(&mut self, stderr: bool, bytes: &[u8]) {
        self.chunk_seen(stderr, bytes, &mut |_| {});
    }

    /// [`Self::chunk`], handing each line it reports to `seen` first.
    pub fn chunk_seen(&mut self, stderr: bool, bytes: &[u8], seen: &mut dyn FnMut(&str)) {
        let splitter = if stderr {
            &mut self.stderr
        } else {
            &mut self.stdout
        };
        for line in splitter.push(bytes) {
            seen(&line);
            self.reporter.log(self.stage, stderr, line);
        }
    }

    /// What the unfinished line of a stream shows now
    /// ([`LineSplitter::drawn`]).
    #[must_use]
    pub fn drawn(&self, stderr: bool) -> Option<String> {
        if stderr {
            self.stderr.drawn()
        } else {
            self.stdout.drawn()
        }
    }

    /// Report what is left after the command ended.
    pub fn finish(&mut self) {
        for (stderr, splitter) in [(false, &mut self.stdout), (true, &mut self.stderr)] {
            if let Some(line) = splitter.finish() {
                self.reporter.log(self.stage, stderr, line);
            }
        }
    }
}

/// Turns output chunks into clean lines: escapes removed, a line that
/// redraws itself (`\r`) kept as last drawn, long lines cut, blank lines
/// dropped.
#[derive(Debug, Default)]
pub struct LineSplitter {
    pending: Vec<u8>,
}

impl LineSplitter {
    /// The lines `bytes` completes.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(bytes);
        let mut lines = Vec::new();
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let raw: Vec<u8> = self.pending.drain(..=end).collect();
            if let Some(line) = clean_line(&raw[..raw.len() - 1]) {
                lines.push(line);
            }
        }
        lines
    }

    /// What the unfinished line shows now: its last drawn segment, one a
    /// carriage return ended (cargo's progress bar, say), cleaned as
    /// [`clean_line`]; `None` when it has none.
    #[must_use]
    pub fn drawn(&self) -> Option<String> {
        let end = self.pending.iter().rposition(|b| *b == b'\r')?;
        clean_line(&self.pending[..end])
    }

    /// The unfinished last line, if any.
    pub fn finish(&mut self) -> Option<String> {
        let raw = std::mem::take(&mut self.pending);
        clean_line(&raw)
    }
}

/// `raw` as shown: the text after its last carriage return, without
/// terminal escapes, trimmed and cut to [`MAX_LINE_CHARS`]. `None` when
/// nothing is left.
#[must_use]
pub fn clean_line(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let text = text.trim_end_matches('\r');
    let text = text.rsplit('\r').next().unwrap_or_default();
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: parameters, then one final byte in @..~.
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                // OSC: up to BEL or ST (ESC \).
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' {
                            chars.next_if_eq(&'\\');
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\t' => out.push_str("    "),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    let trimmed = out.trim_end();
    if trimmed.trim().is_empty() {
        return None;
    }
    if trimmed.chars().count() > MAX_LINE_CHARS {
        let mut cut: String = trimmed.chars().take(MAX_LINE_CHARS - 1).collect();
        cut.push('…');
        return Some(cut);
    }
    Some(trimmed.to_string())
}

/// `bytes` as `1.5 GiB`, `512 MiB`, `12 KiB` or `80 B`.
#[must_use]
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut unit = 0;
    let mut whole = bytes;
    let mut rest = 0;
    while whole >= 1024 && unit < UNITS.len() - 1 {
        rest = whole % 1024;
        whole /= 1024;
        unit += 1;
    }
    if unit == 0 || whole >= 10 || rest == 0 {
        format!("{whole} {}", UNITS[unit])
    } else {
        format!("{whole}.{} {}", rest * 10 / 1024, UNITS[unit])
    }
}
