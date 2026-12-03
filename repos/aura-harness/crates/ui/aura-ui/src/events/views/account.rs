//! The signed-in zOS account, for Profile.

/// Who is signed in to zOS and since when. It never holds a token or any
/// other secret: only what Profile shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZosAccountView {
    /// Primary zID, e.g. `0://alice`
    pub zid: String,
    /// zOS user id
    pub user_id: String,
    /// When the session was made at sign-in, in Unix milliseconds
    pub signed_in_at_ms: i64,
}
