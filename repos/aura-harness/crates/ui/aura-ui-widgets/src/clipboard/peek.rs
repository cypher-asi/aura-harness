//! Whether the clipboard holds anything to paste, asked without reading
//! what it holds, so a menu can grey out Paste when there is nothing.
//!
//! Only "empty" is ever acted on: a clipboard whose state can't be told
//! (no tool, or a system where asking is too slow to do on a right
//! click) answers [`Peek::Unknown`], and Paste stays on.

/// What [`peek`] could tell of the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peek {
    /// It holds text or an image
    Filled,
    /// It holds nothing
    Empty,
    /// No answer to be had
    Unknown,
}

/// Formats every X11 clipboard owner lists, which say nothing of what
/// it holds.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
const X11_META: &[&str] = &["TARGETS", "TIMESTAMP", "MULTIPLE", "SAVE_TARGETS", "DELETE"];

/// Whether the clipboard holds anything, from the formats it lists.
///
/// On Wayland `wl-paste --list-types`, on X11 `xclip`'s `TARGETS`; on
/// macOS AppleScript's `clipboard info`. Windows answers
/// [`Peek::Unknown`]: PowerShell is too slow to start on a right click.
#[must_use]
pub fn peek() -> Peek {
    peek_here()
}

#[cfg(not(any(target_os = "macos", windows)))]
fn peek_here() -> Peek {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        match super::capture("wl-paste", &["--list-types"]) {
            Ok(types) => return listed(&String::from_utf8_lossy(&types), &[]),
            // `wl-paste` fails when the clipboard is empty.
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Peek::Empty,
            Err(_) => {}
        }
    }
    if std::env::var_os("DISPLAY").is_some() {
        let args = ["-selection", "clipboard", "-t", "TARGETS", "-o"];
        match super::capture("xclip", &args) {
            Ok(types) => return listed(&String::from_utf8_lossy(&types), X11_META),
            // `xclip` fails when nothing owns the clipboard.
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Peek::Empty,
            Err(_) => {}
        }
    }
    Peek::Unknown
}

#[cfg(target_os = "macos")]
fn peek_here() -> Peek {
    match super::capture("osascript", &["-e", "clipboard info"]) {
        Ok(info) => listed(&String::from_utf8_lossy(&info), &[]),
        Err(_) => Peek::Unknown,
    }
}

#[cfg(windows)]
fn peek_here() -> Peek {
    Peek::Unknown
}

/// [`Peek::Filled`] when `types` lists a format other than `meta`, one
/// a line or comma-separated, else [`Peek::Empty`].
fn listed(types: &str, meta: &[&str]) -> Peek {
    let holds = types
        .split(['\n', ','])
        .map(str::trim)
        .any(|kind| !kind.is_empty() && !meta.contains(&kind));
    if holds {
        Peek::Filled
    } else {
        Peek::Empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_format_means_filled_and_only_meta_means_empty() {
        let cases = [
            ("text/plain\nimage/png\n", &[][..], Peek::Filled),
            ("", &[][..], Peek::Empty),
            ("\n", &[][..], Peek::Empty),
            ("TARGETS\nTIMESTAMP\n", X11_META, Peek::Empty),
            ("TARGETS\nUTF8_STRING\n", X11_META, Peek::Filled),
            ("«class utf8», 5, string, 5", &[][..], Peek::Filled),
        ];
        for (types, meta, peek) in cases {
            assert_eq!(listed(types, meta), peek, "{types:?}");
        }
    }
}
