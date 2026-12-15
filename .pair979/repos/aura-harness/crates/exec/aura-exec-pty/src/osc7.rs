//! OSC 7, the folder the shell is in (`ESC ] 7 ; file://host/path BEL`),
//! found in the raw output. The emulator ignores the sequence, so the
//! bytes are scanned for it before they reach the emulator. A sequence may
//! be split across reads: the scanner keeps its state between calls.

use std::path::PathBuf;

/// Longest OSC body kept; a longer one is not a folder and is dropped.
const MAX_BODY: usize = 4096;
const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    /// Outside any escape sequence
    #[default]
    Ground,
    /// After ESC
    Escape,
    /// Inside an OSC, its body being collected
    Osc,
    /// After ESC inside an OSC: `\` ends it
    OscEscape,
}

/// Finds OSC 7 sequences in a stream of terminal output.
#[derive(Debug, Default)]
pub struct Osc7Scanner {
    state: State,
    body: Vec<u8>,
    /// The body grew past [`MAX_BODY`]: ignore it
    overflow: bool,
}

impl Osc7Scanner {
    /// Scan `bytes`, the next output, and return the folder of the last
    /// OSC 7 that ended in them, if one did.
    pub fn scan(&mut self, bytes: &[u8]) -> Option<PathBuf> {
        // Most output has no OSC at all: skip to the first ESC.
        if self.state == State::Ground && !bytes.contains(&ESC) {
            return None;
        }
        let mut found = None;
        for &byte in bytes {
            if let Some(dir) = self.step(byte) {
                found = Some(dir);
            }
        }
        found
    }

    fn step(&mut self, byte: u8) -> Option<PathBuf> {
        match (self.state, byte) {
            (State::Ground, ESC) => self.state = State::Escape,
            (State::Ground, _) => {}
            (State::Escape, b']') => {
                self.state = State::Osc;
                self.body.clear();
                self.overflow = false;
            }
            (State::Escape, ESC) => {}
            (State::Escape, _) => self.state = State::Ground,
            (State::Osc, BEL) => return self.finish(),
            (State::Osc, ESC) => self.state = State::OscEscape,
            (State::Osc, _) => self.push(byte),
            (State::OscEscape, b'\\') => return self.finish(),
            // ESC inside an OSC that isn't ST cancels it and starts a
            // new sequence.
            (State::OscEscape, b']') => {
                self.state = State::Osc;
                self.body.clear();
                self.overflow = false;
            }
            (State::OscEscape, _) => self.state = State::Ground,
        }
        None
    }

    fn push(&mut self, byte: u8) {
        if self.body.len() < MAX_BODY {
            self.body.push(byte);
        } else {
            self.overflow = true;
        }
    }

    fn finish(&mut self) -> Option<PathBuf> {
        self.state = State::Ground;
        if self.overflow {
            return None;
        }
        let rest = self.body.strip_prefix(b"7;")?;
        folder_of(rest)
    }
}

/// The folder an OSC 7 body names: `file://host/path`, percent-encoded,
/// or a bare absolute path. The host is not checked: the shell runs on
/// this computer.
fn folder_of(uri: &[u8]) -> Option<PathBuf> {
    let text = std::str::from_utf8(uri).ok()?;
    let path = match text.strip_prefix("file://") {
        Some(rest) => &rest[rest.find('/')?..],
        None if text.starts_with('/') => text,
        None => return None,
    };
    let decoded = percent_decode(path.as_bytes());
    let decoded = String::from_utf8(decoded).ok()?;
    (!decoded.is_empty()).then(|| PathBuf::from(decoded))
}

/// `%XX` turned back into its byte; a `%` not followed by two hex digits
/// stays as it is.
fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|pair| pair.iter().all(u8::is_ascii_hexdigit))
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (byte, hex) {
            (b'%', Some(value)) => {
                out.push(value);
                i += 3;
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    out
}
