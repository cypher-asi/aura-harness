//! [`ImageView`]: an image open in the image viewer, drawn as cells.

use super::ImagePreview;
use ratatui::text::Line;
use std::sync::Arc;

/// An image open in the image viewer, drawn as cells at the size of the
/// last frame.
#[derive(Debug, Clone)]
pub struct ImageView {
    /// The image
    pub preview: Arc<ImagePreview>,
    /// Its name, `shot.png`
    pub title: String,
    /// The image drawn at the size of the last frame
    drawn: Option<((u16, u16), Vec<Line<'static>>)>,
}

impl PartialEq for ImageView {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.preview, &other.preview) && self.title == other.title
    }
}

impl Eq for ImageView {}

impl ImageView {
    /// Show `preview` under `title`.
    #[must_use]
    pub const fn new(preview: Arc<ImagePreview>, title: String) -> Self {
        Self {
            preview,
            title,
            drawn: None,
        }
    }

    /// The image fitted to `cols` by `rows`, drawn again only when the
    /// size changes.
    pub fn lines(&mut self, cols: u16, rows: u16) -> &[Line<'static>] {
        if self
            .drawn
            .as_ref()
            .is_none_or(|(size, _)| *size != (cols, rows))
        {
            self.drawn = Some(((cols, rows), self.preview.lines(cols, rows)));
        }
        self.drawn
            .as_ref()
            .map_or(&[], |(_, lines)| lines.as_slice())
    }

    /// `1024×768 · PNG · 1.20 MiB`.
    #[must_use]
    pub fn info(&self) -> String {
        let kind = self
            .preview
            .media_type()
            .strip_prefix("image/")
            .unwrap_or("image")
            .to_uppercase();
        #[expect(clippy::cast_precision_loss, reason = "a file size to two places")]
        let mib = self.preview.bytes().len() as f64 / (1024.0 * 1024.0);
        match self.preview.size() {
            Some((w, h)) => format!("{w}×{h} · {kind} · {mib:.2} MiB"),
            None => format!("{kind} · {mib:.2} MiB"),
        }
    }

    /// Open the image in the system's viewer, from a copy in the temp
    /// folder.
    ///
    /// # Errors
    /// Returns why the copy could not be written or the viewer started.
    pub fn open_externally(&self) -> std::io::Result<std::path::PathBuf> {
        open_image_copy(self.preview.bytes(), self.preview.media_type())
    }
}

/// Open image `bytes` of `media_type` in the system's viewer, from a copy
/// in the temp folder named by their hash, never from where they are
/// kept; returns the copy's path.
///
/// # Errors
/// Returns why the copy could not be written or the viewer started.
pub fn open_image_copy(bytes: &[u8], media_type: &str) -> std::io::Result<std::path::PathBuf> {
    let path = image_copy_path(bytes, media_type);
    std::fs::write(&path, bytes)?;
    open_with_system(&path)?;
    Ok(path)
}

/// Where [`open_image_copy`] writes its copy of `bytes`.
#[must_use]
pub fn image_copy_path(bytes: &[u8], media_type: &str) -> std::path::PathBuf {
    let extension = match media_type {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(bytes, &mut hasher);
    let name = format!(
        "aura-image-{:016x}.{extension}",
        std::hash::Hasher::finish(&hasher)
    );
    std::env::temp_dir().join(name)
}

/// Open `target`, a file or a web page, in the app the system picks for
/// it.
///
/// # Errors
/// Returns why the opener could not be started.
pub fn open_with_system(target: impl AsRef<std::ffi::OsStr>) -> std::io::Result<()> {
    let mut child = opener_command(target.as_ref())?
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    // Reap the opener when it exits; it hands off to the viewer at once.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Keep the target opaque: it is data from chat, not a command line.
fn opener_command(target: &std::ffi::OsStr) -> std::io::Result<std::process::Command> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot")
            .ok_or_else(|| std::io::Error::other("missing SystemRoot"))?;
        Ok(windows_opener(target, std::path::Path::new(&root)))
    } else {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let mut command = std::process::Command::new(program);
        command.arg(target);
        Ok(command)
    }
}

// Pass a literal FileName to the registered handler. Unlike cmd /C start,
// this does not interpret percent escapes or query separators as commands.
fn windows_opener(target: &std::ffi::OsStr, root: &std::path::Path) -> std::process::Command {
    let program = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = std::process::Command::new(program);
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "$p = New-Object System.Diagnostics.ProcessStartInfo; \
             $p.UseShellExecute = $true; $p.FileName = $env:AURA_OPEN_TARGET; \
             [void][System.Diagnostics.Process]::Start($p)",
    ]);
    command.env("AURA_OPEN_TARGET", target);
    command
}

#[cfg(test)]
mod opener_tests {
    use super::{opener_command, windows_opener};
    use std::{ffi::OsStr, path::Path};

    #[test]
    fn original_address_is_data_not_command_text() {
        let address = OsStr::new("https://example.org/a%20b?first=1&second=$(value)");
        let command = windows_opener(address, Path::new("Windows"));
        assert!(command
            .get_envs()
            .any(|(k, v)| k == "AURA_OPEN_TARGET" && v == Some(address)));
        assert!(command
            .get_args()
            .all(|arg| !arg.to_string_lossy().contains(address.to_str().unwrap())));
        if !cfg!(windows) {
            let command = opener_command(address).unwrap();
            assert!(command.get_args().eq([address]));
            assert_eq!(
                command.get_program(),
                OsStr::new(if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                })
            );
        }
    }
}
