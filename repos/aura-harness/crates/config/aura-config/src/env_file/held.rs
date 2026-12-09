//! Secrets the `.env` files may hold that the app never uses and never
//! exports: no agent shell, tool or other command the app starts may
//! inherit them.
//!
//! The one such secret is [`BLOB_READ_WRITE_TOKEN`], the read-write token
//! of a Vercel Blob store. The app used to keep chat attachments in Blob
//! with it; now aura-api holds it, and the app uploads through aura-api
//! with the signed-in user's token (`docs/attachments.md`). A token left
//! in a `.env` (a Vercel project's own, say) is still kept out of the
//! environment, and one in the environment the app started with is taken
//! out of it.

/// Name of the Vercel Blob read-write token, as `vercel env pull` writes it.
pub const BLOB_READ_WRITE_TOKEN: &str = "BLOB_READ_WRITE_TOKEN";

/// Whether `name` is never exported from an env file.
pub(super) fn is_withheld(name: &str) -> bool {
    name == BLOB_READ_WRITE_TOKEN
}

/// Take the withheld secrets out of the process environment, so no child
/// process inherits them. Runs where [`super::load`] runs: at the top of
/// `main`, before any threads start.
pub(super) fn take_from_process() {
    if std::env::var_os(BLOB_READ_WRITE_TOKEN).is_some() {
        std::env::remove_var(BLOB_READ_WRITE_TOKEN);
    }
}
