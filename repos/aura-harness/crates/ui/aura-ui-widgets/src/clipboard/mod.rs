//! Copying text to the system clipboard from inside the TUI, reading an
//! image (or text) back for a paste, and telling whether it holds
//! anything ([`peek`]).

mod peek;
pub use peek::{peek, Peek};

use base64::Engine;
use std::io::{self, Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

/// How long a clipboard tool may take to answer. The UI waits for it, so
/// a tool stuck on a dead display server must not freeze the terminal.
const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// Most bytes read from a clipboard tool. Anything larger is far past the
/// image size limit and the input's text limit, so it is refused rather
/// than held in memory, and never handed on cut short.
pub const MAX_READ_BYTES: u64 = 32 * 1024 * 1024;

/// Image types asked for, in order of preference.
const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

/// What the clipboard holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clipboard {
    /// Image bytes, as the clipboard tool gave them
    Image(Vec<u8>),
    /// Text
    Text(String),
    /// Nothing pasteable
    Empty,
}

/// Which of the system's selections a paste reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// The clipboard: what a Copy put there
    Clipboard,
    /// The primary selection of X11 and Wayland: the text selected last,
    /// which a middle click pastes. Only Linux and the BSDs have one;
    /// elsewhere it reads as [`Clipboard::Empty`].
    Primary,
}

/// Read the clipboard, preferring an image over text.
///
/// # Errors
/// Returns an error when no clipboard tool is available or it fails.
pub fn read() -> io::Result<Clipboard> {
    read_selection(Selection::Clipboard)
}

/// Read `selection`: the clipboard preferring an image over text, the
/// primary selection as text only.
///
/// # Errors
/// Returns an error when no clipboard tool is available or it fails.
pub fn read_selection(selection: Selection) -> io::Result<Clipboard> {
    let text = match selection {
        Selection::Clipboard => {
            if let Some(image) = read_image()? {
                return Ok(Clipboard::Image(image));
            }
            read_text()?
        }
        Selection::Primary => read_primary_text()?,
    };
    Ok(match text {
        Some(text) if !text.is_empty() => Clipboard::Text(text),
        _ => Clipboard::Empty,
    })
}

#[cfg(not(any(target_os = "macos", windows)))]
/// An image on the clipboard, if it holds one, for a reader that gets
/// the clipboard's text another way.
///
/// # Errors
/// Returns an error when no clipboard tool is available or it fails.
pub fn read_image() -> io::Result<Option<Vec<u8>>> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let x11 = std::env::var_os("DISPLAY").is_some();
    let mut tool_ran = false;
    if wayland {
        match capture("wl-paste", &["--list-types"]) {
            Ok(types) => {
                return match preferred_image_type(&String::from_utf8_lossy(&types)) {
                    Some(kind) => capture("wl-paste", &["--no-newline", "--type", kind]).map(Some),
                    None => Ok(None),
                };
            }
            // `wl-paste` fails when the clipboard is empty.
            Err(e) => tool_ran |= e.kind() != io::ErrorKind::NotFound,
        }
    }
    if x11 {
        match capture("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"]) {
            Ok(types) => {
                return match preferred_image_type(&String::from_utf8_lossy(&types)) {
                    Some(kind) => {
                        capture("xclip", &["-selection", "clipboard", "-t", kind, "-o"]).map(Some)
                    }
                    None => Ok(None),
                };
            }
            Err(e) => tool_ran |= e.kind() != io::ErrorKind::NotFound,
        }
    }
    if tool_ran {
        return Ok(None);
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no clipboard tool found (install wl-clipboard or xclip)",
    ))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn read_text() -> io::Result<Option<String>> {
    let mut tools: Vec<(&str, &[&str])> = Vec::new();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        tools.push(("wl-paste", &["--no-newline"]));
    }
    if std::env::var_os("DISPLAY").is_some() {
        tools.push(("xclip", &["-selection", "clipboard", "-o"]));
    }
    first_text(&tools)
}

#[cfg(target_os = "macos")]
/// An image on the clipboard, if it holds one, for a reader that gets
/// the clipboard's text another way.
///
/// # Errors
/// Returns an error when no clipboard tool is available or it fails.
pub fn read_image() -> io::Result<Option<Vec<u8>>> {
    // AppleScript prints PNG data as `«data PNGf89504E47…»`.
    let script = "the clipboard as «class PNGf»";
    match capture("osascript", &["-e", script]) {
        Ok(out) => Ok(decode_applescript_data(&String::from_utf8_lossy(&out))),
        Err(_) => Ok(None),
    }
}

#[cfg(target_os = "macos")]
fn read_text() -> io::Result<Option<String>> {
    first_text(&[("pbpaste", &[])])
}

#[cfg(windows)]
/// An image on the clipboard, if it holds one, for a reader that gets
/// the clipboard's text another way.
///
/// # Errors
/// Returns an error when no clipboard tool is available or it fails.
pub fn read_image() -> io::Result<Option<Vec<u8>>> {
    let script = "Add-Type -AssemblyName System.Windows.Forms; \
        $img = [Windows.Forms.Clipboard]::GetImage(); \
        if ($img) { $ms = New-Object IO.MemoryStream; \
        $img.Save($ms, [Drawing.Imaging.ImageFormat]::Png); \
        [Convert]::ToBase64String($ms.ToArray()) }";
    let out = capture("powershell", &["-NoProfile", "-STA", "-Command", script])?;
    let encoded = String::from_utf8_lossy(&out);
    let encoded = encoded.trim();
    if encoded.is_empty() {
        return Ok(None);
    }
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map(Some)
        .map_err(|e| io::Error::other(format!("clipboard image is not base64: {e}")))
}

#[cfg(windows)]
fn read_text() -> io::Result<Option<String>> {
    first_text(&[(
        "powershell",
        &["-NoProfile", "-Command", "Get-Clipboard -Raw"],
    )])
}

#[cfg(not(any(target_os = "macos", windows)))]
fn read_primary_text() -> io::Result<Option<String>> {
    let mut tools: Vec<(&str, &[&str])> = Vec::new();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        tools.push(("wl-paste", &["--primary", "--no-newline"]));
    }
    if std::env::var_os("DISPLAY").is_some() {
        tools.push(("xclip", &["-selection", "primary", "-o"]));
    }
    first_text(&tools)
}

/// macOS and Windows have no primary selection.
#[cfg(any(target_os = "macos", windows))]
#[allow(clippy::unnecessary_wraps)]
fn read_primary_text() -> io::Result<Option<String>> {
    Ok(None)
}

/// Text from the first of `tools` that answers.
fn first_text(tools: &[(&str, &[&str])]) -> io::Result<Option<String>> {
    let mut last_error = None;
    for (program, args) in tools {
        match capture(program, args) {
            Ok(out) => return Ok(Some(String::from_utf8_lossy(&out).into_owned())),
            // Too much to paste is the answer, not a tool that is missing.
            Err(e) if e.kind() == io::ErrorKind::FileTooLarge => return Err(e),
            Err(e) => last_error = Some(e),
        }
    }
    match last_error {
        Some(e) if e.kind() == io::ErrorKind::NotFound => Err(e),
        _ => Ok(None),
    }
}

/// The first of [`IMAGE_TYPES`] listed in `types`, one MIME type per line.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn preferred_image_type(types: &str) -> Option<&'static str> {
    IMAGE_TYPES
        .iter()
        .find(|wanted| types.lines().any(|line| line.trim() == **wanted))
        .copied()
}

/// Bytes of an AppleScript `«data XXXXhex»` literal.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn decode_applescript_data(out: &str) -> Option<Vec<u8>> {
    let body = out.trim().strip_prefix("«data ")?.strip_suffix('»')?;
    let hex = body.get(4..)?;
    if hex.len() % 2 != 0 {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Run `program` and return what it printed, giving up after
/// [`READ_TIMEOUT`].
fn capture(program: &str, args: &[&str]) -> io::Result<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        return Err(io::Error::other(format!("{program} has no output")));
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        // One byte past the cap tells a full clipboard from one cut short.
        let result = stdout
            .take(MAX_READ_BYTES + 1)
            .read_to_end(&mut out)
            .map(|_| out);
        let _ = tx.send(result);
    });
    let Ok(read) = rx.recv_timeout(READ_TIMEOUT) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!(
                "{program} did not answer within {}s",
                READ_TIMEOUT.as_secs()
            ),
        ));
    };
    let out = read?;
    if over_cap(&out) {
        // A tool still writing past the cap would block on a full pipe
        // forever. Its exit is of no interest: the read is refused.
        if let Err(error) = child.kill() {
            tracing::debug!(%program, %error, "Could not stop a clipboard tool past the cap");
        }
        if let Err(error) = child.wait() {
            tracing::debug!(%program, %error, "Could not reap a clipboard tool past the cap");
        }
        return Err(too_large());
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!("{program} exited with {status}")));
    }
    Ok(out)
}

/// Whether a clipboard tool printed more than [`MAX_READ_BYTES`].
fn over_cap(out: &[u8]) -> bool {
    out.len() as u64 > MAX_READ_BYTES
}

/// The error for a clipboard past [`MAX_READ_BYTES`]: what it holds is
/// refused whole, never pasted cut short.
fn too_large() -> io::Error {
    io::Error::new(
        io::ErrorKind::FileTooLarge,
        format!(
            "the clipboard holds more than {} MB; nothing was pasted",
            MAX_READ_BYTES / (1024 * 1024)
        ),
    )
}

/// Put `text` on the clipboard.
///
/// Writes an OSC 52 escape to `out`, which most terminals (and SSH
/// sessions) honour, and also pipes the text to the platform clipboard
/// tool, because VTE-based terminals such as GNOME Console ignore OSC 52.
///
/// # Errors
/// Returns the error from writing the escape to `out`.
pub fn copy(out: &mut impl Write, text: &str) -> io::Result<()> {
    out.write_all(osc52(text).as_bytes())?;
    out.flush()?;
    copy_with_system_tool(text);
    Ok(())
}

fn osc52(text: &str) -> String {
    format!(
        "\x1b]52;c;{}\x07",
        base64::engine::general_purpose::STANDARD.encode(text)
    )
}

#[cfg(target_os = "macos")]
fn copy_with_system_tool(text: &str) {
    let _ = pipe_to("pbcopy", &[], text.as_bytes());
}

#[cfg(windows)]
fn copy_with_system_tool(text: &str) {
    // `clip` reads UTF-16LE when the input starts with a BOM.
    let input: Vec<u8> = std::iter::once(0xFEFF_u16)
        .chain(text.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    let _ = pipe_to("clip", &[], &input);
}

#[cfg(not(any(target_os = "macos", windows)))]
fn copy_with_system_tool(text: &str) {
    let wayland: &[(&str, &[&str])] = &[("wl-copy", &[])];
    let x11: &[(&str, &[&str])] = &[
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    let mut tools = Vec::new();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        tools.extend_from_slice(wayland);
    }
    if std::env::var_os("DISPLAY").is_some() {
        tools.extend_from_slice(x11);
    }
    for (program, args) in tools {
        if pipe_to(program, args, text.as_bytes()).is_ok() {
            return;
        }
    }
}

fn pipe_to(program: &str, args: &[&str], input: &[u8]) -> io::Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input)?;
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc52_escape_carries_base64_text() {
        assert_eq!(osc52("hi"), "\x1b]52;c;aGk=\x07");
    }

    #[test]
    fn picks_the_preferred_listed_image_type() {
        let listed = "text/plain\nimage/jpeg\nimage/png\n";
        assert_eq!(preferred_image_type(listed), Some("image/png"));
        assert_eq!(preferred_image_type("text/plain\nUTF8_STRING"), None);
    }

    #[test]
    fn decodes_applescript_png_data() {
        assert_eq!(
            decode_applescript_data("«data PNGf89504E47»\n"),
            Some(vec![0x89, 0x50, 0x4E, 0x47])
        );
        assert_eq!(decode_applescript_data("missing value"), None);
    }

    #[cfg(unix)]
    #[test]
    fn capture_returns_output_and_reports_failure() {
        assert_eq!(capture("printf", &["abc"]).unwrap(), b"abc");
        assert!(capture("false", &[]).is_err());
        let missing = capture("aura-no-such-clipboard-tool", &[]).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_clipboard_past_the_cap_is_refused_not_cut() {
        let cap = usize::try_from(MAX_READ_BYTES).unwrap();
        assert!(!over_cap(&vec![b'x'; cap]), "exactly the cap is whole");
        assert!(over_cap(&vec![b'x'; cap + 1]));
        let error = too_large();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        assert!(error.to_string().contains("nothing was pasted"), "{error}");
    }
}
