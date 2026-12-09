//! Secrets the `.env` files may hold that the app never uses or exports:
//! they belong to a server, and the process environment is inherited by
//! every agent shell.
//!
//! The one such name is [`BLOB_READ_WRITE_TOKEN`], the read-write token of
//! the Vercel Blob store chat attachments are kept in. It lives on the hub
//! (the gateway's environment) only; the app stores attachments through
//! the hub and never reads the token. A value left in a `.env` file, or in
//! the environment the app was started with, is kept out of the process
//! environment, so nothing the app starts inherits it.

/// Name of the Vercel Blob read-write token, as Vercel's `vercel env
/// pull` writes it.
pub const BLOB_READ_WRITE_TOKEN: &str = "BLOB_READ_WRITE_TOKEN";

/// Whether `name` is never exported from an env file.
pub(super) fn is_held(name: &str) -> bool {
    name == BLOB_READ_WRITE_TOKEN
}

/// Take the token out of the process environment, unread, so no child
/// process inherits it. Runs where [`super::load`] runs: at the top of
/// `main`, before any threads start.
pub(super) fn drop_from_process() {
    if std::env::var_os(BLOB_READ_WRITE_TOKEN).is_some() {
        std::env::remove_var(BLOB_READ_WRITE_TOKEN);
    }
}
