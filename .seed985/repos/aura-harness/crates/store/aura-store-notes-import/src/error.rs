//! Why an import failed.

use std::path::PathBuf;

/// Why textcat's data couldn't be read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ImportError {
    /// A file couldn't be read or copied.
    #[error("{context} {path}: {source}")]
    Io {
        /// What was being done
        context: &'static str,
        /// Which file
        path: PathBuf,
        /// What failed
        #[source]
        source: std::io::Error,
    },
    /// `settings.json` isn't JSON.
    #[error("textcat's settings at {path} aren't JSON: {source}")]
    Settings {
        /// The file
        path: PathBuf,
        /// What failed
        #[source]
        source: serde_json::Error,
    },
    /// A database couldn't be opened or read.
    #[error("textcat's database {path}: {source}")]
    Sqlite {
        /// The file
        path: PathBuf,
        /// What failed
        #[source]
        source: rusqlite::Error,
    },
}

pub(crate) fn io(
    context: &'static str,
    path: &std::path::Path,
) -> impl FnOnce(std::io::Error) -> ImportError {
    let path = path.to_path_buf();
    move |source| ImportError::Io {
        context,
        path,
        source,
    }
}

pub(crate) fn sqlite(path: &std::path::Path) -> impl FnOnce(rusqlite::Error) -> ImportError {
    let path = path.to_path_buf();
    move |source| ImportError::Sqlite { path, source }
}
