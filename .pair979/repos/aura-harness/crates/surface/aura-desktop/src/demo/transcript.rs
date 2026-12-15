//! What the demo session was sent, kept for checks that drive the window
//! from outside (`scripts/ime_check/`): with `AURA_DESKTOP_DEMO_TRANSCRIPT`
//! naming a file, the text of every message sent is appended to it,
//! each followed by an ASCII record separator, so a check can read back
//! exactly what reached the session, newlines and all.

use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// The variable naming the transcript file.
const VAR: &str = "AURA_DESKTOP_DEMO_TRANSCRIPT";

/// Ends each message in the file; text typed in the input can't hold it.
pub const SEPARATOR: char = '\u{1e}';

/// Where sent messages are written, if anywhere.
#[derive(Debug, Default)]
pub struct Transcript {
    path: Option<PathBuf>,
}

impl Transcript {
    /// The transcript `AURA_DESKTOP_DEMO_TRANSCRIPT` asks for; none when
    /// it is unset or empty.
    pub fn from_env() -> Self {
        Self::at(std::env::var_os(VAR).map(PathBuf::from))
    }

    /// A transcript written to `path`, or none.
    pub fn at(path: Option<PathBuf>) -> Self {
        Self {
            path: path.filter(|path| !path.as_os_str().is_empty()),
        }
    }

    /// Append `text`, a message sent. A failed write is logged, not
    /// fatal: the demo goes on without its transcript.
    pub async fn note(&self, text: &str) {
        let Some(path) = &self.path else {
            return;
        };
        if let Err(error) = append(path, text).await {
            tracing::warn!(path = %path.display(), %error, "writing the demo transcript");
        }
    }
}

async fn append(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    file.write_all(format!("{text}{SEPARATOR}").as_bytes())
        .await?;
    file.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "aura_demo_transcript_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    fn messages(path: &Path) -> Vec<String> {
        let written = std::fs::read_to_string(path).expect("transcript written");
        let mut messages: Vec<String> = written.split(SEPARATOR).map(String::from).collect();
        assert_eq!(messages.pop().as_deref(), Some(""), "ends with a separator");
        messages
    }

    #[tokio::test]
    async fn sent_messages_are_appended_in_order() {
        let path = temp_file("order");
        let transcript = Transcript::at(Some(path.clone()));
        transcript.note("日本中文").await;
        transcript.note("second").await;
        assert_eq!(messages(&path), ["日本中文", "second"]);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn newlines_and_wide_text_are_kept_whole() {
        let path = temp_file("lines");
        let transcript = Transcript::at(Some(path.clone()));
        transcript.note("日本語\nにほ\n").await;
        assert_eq!(messages(&path), ["日本語\nにほ\n"]);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn no_path_writes_nothing() {
        let transcript = Transcript::at(Some(PathBuf::new()));
        assert!(transcript.path.is_none());
        Transcript::at(None).note("unseen").await;
    }
}
