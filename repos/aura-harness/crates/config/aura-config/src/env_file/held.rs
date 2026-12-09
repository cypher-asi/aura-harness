//! Secrets the `.env` files hold for the app alone: read into memory,
//! never into the process environment, which every agent shell inherits.
//!
//! The one such secret is [`BLOB_READ_WRITE_TOKEN`], the read-write token
//! of the Vercel Blob store chat attachments are kept in.
//!
//! ## Where it is looked for
//!
//! 1. The process environment as the app started. It is taken out of the
//!    environment at once, so nothing the app starts inherits it.
//! 2. `.env.local`, then `.env`, in the working directory and each of its
//!    parents, nearest first (`vercel env pull` writes `.env.local`).
//! 3. `AURA_HOME/.env.local`, then `AURA_HOME/.env`.
//!
//! The first non-empty value wins. Only the file's path is ever recorded
//! or logged.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use zeroize::Zeroizing;

use super::{read_bounded, EnvFileReport};

/// Name of the Vercel Blob read-write token, as Vercel's `vercel env
/// pull` writes it.
pub const BLOB_READ_WRITE_TOKEN: &str = "BLOB_READ_WRITE_TOKEN";

/// Env file names searched for held secrets, in each folder, in order.
const HELD_FILE_NAMES: &[&str] = &[".env.local", ".env"];

/// The token found by the last load, if any.
static BLOB_TOKEN: Mutex<Option<Zeroizing<String>>> = Mutex::new(None);

/// Whether `name` is held by the app and never exported.
pub(super) fn is_held(name: &str) -> bool {
    name == BLOB_READ_WRITE_TOKEN
}

/// The Vercel Blob read-write token the app was given, if any: from the
/// process environment it started with, or from a `.env.local` or `.env`
/// file (see the module docs).
#[must_use]
pub fn blob_token() -> Option<Zeroizing<String>> {
    BLOB_TOKEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Take the token out of the process environment, so no child process
/// inherits it. Runs where [`super::load`] runs: at the top of `main`,
/// before any threads start.
pub(super) fn take_from_process() -> Option<Zeroizing<String>> {
    let value = std::env::var(BLOB_READ_WRITE_TOKEN)
        .ok()
        .map(Zeroizing::new);
    if std::env::var_os(BLOB_READ_WRITE_TOKEN).is_some() {
        std::env::remove_var(BLOB_READ_WRITE_TOKEN);
    }
    value.filter(|token| !token.trim().is_empty())
}

/// Keep the token: `from_process` if the app started with one, else the
/// first one the env files hold. A token already kept stays when none is
/// found now.
pub(super) fn keep_blob_token(
    from_process: Option<Zeroizing<String>>,
    cwd: Option<&Path>,
    aura_home: Option<&Path>,
    report: &mut EnvFileReport,
) {
    let found = match from_process {
        Some(token) => Some(token),
        None => find_blob_token(cwd, aura_home, report).map(|(token, path)| {
            report.blob_token_file = Some(path);
            token
        }),
    };
    if let Some(token) = found {
        *BLOB_TOKEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(token);
    }
}

/// The first non-empty [`BLOB_READ_WRITE_TOKEN`] in the env files, and
/// the file it is in. Files that can't be read are noted in `report`.
pub(super) fn find_blob_token(
    cwd: Option<&Path>,
    aura_home: Option<&Path>,
    report: &mut EnvFileReport,
) -> Option<(Zeroizing<String>, PathBuf)> {
    let folders = cwd.into_iter().flat_map(Path::ancestors).chain(aura_home);
    let files = folders.flat_map(|dir| HELD_FILE_NAMES.iter().map(move |name| dir.join(name)));
    for path in files.filter(|path| path.is_file()) {
        match token_in(&path) {
            Ok(Some(token)) => {
                if let Some(warning) = super::permission_warning(&path, BLOB_READ_WRITE_TOKEN) {
                    report.warnings.push(warning);
                }
                return Some((token, path));
            }
            Ok(None) => {}
            Err(warning) => report.warnings.push(warning),
        }
    }
    None
}

/// The non-empty [`BLOB_READ_WRITE_TOKEN`] `path` sets, if it sets one.
/// Lines after one that doesn't parse are not read, as the loader does.
fn token_in(path: &Path) -> Result<Option<Zeroizing<String>>, String> {
    let contents = read_bounded(path)?;
    let text = contents.strip_prefix('\u{feff}').unwrap_or(&contents);
    for item in dotenvy::from_read_iter(text.as_bytes()) {
        let Ok((name, value)) = item else {
            break;
        };
        let value = Zeroizing::new(value);
        if name == BLOB_READ_WRITE_TOKEN && !value.trim().is_empty() {
            return Ok(Some(value));
        }
    }
    Ok(None)
}
