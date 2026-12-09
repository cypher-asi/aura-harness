//! Where the app reaches aura-api, the backend Aura API
//! (`repos/aura-api`): the hosted service that holds the server-side
//! secrets, such as the Vercel Blob token chat attachments are kept with.
//! The app calls it with the signed-in user's zOS token and holds no
//! secret of its own for it.
//!
//! Like [`crate::gateway_env`], this stays outside
//! [`crate::ENV_VAR_NAMES`]: its one reader (the upload store) takes it
//! here.

/// aura-api's origin, `https://host[:port]`.
pub const AURA_API_URL: &str = "AURA_API_URL";

/// aura-api's origin when [`AURA_API_URL`] is unset: Render's address for
/// a service named `aura-api`, where `repos/aura-api/README.md` deploys it.
pub const DEFAULT_AURA_API_URL: &str = "https://aura-api.onrender.com";

/// aura-api's origin: [`AURA_API_URL`] when set to something other than
/// blanks (trimmed), else [`DEFAULT_AURA_API_URL`].
#[must_use]
pub fn aura_api_url() -> String {
    url_from(|name| std::env::var(name).ok())
}

fn url_from(lookup: impl Fn(&str) -> Option<String>) -> String {
    lookup(AURA_API_URL)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_AURA_API_URL.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_url_wins_and_blanks_fall_back_to_the_default() {
        assert_eq!(url_from(|_| None), DEFAULT_AURA_API_URL);
        assert_eq!(url_from(|_| Some("  ".to_string())), DEFAULT_AURA_API_URL);
        assert_eq!(
            url_from(|_| Some(" http://127.0.0.1:8080 ".to_string())),
            "http://127.0.0.1:8080"
        );
    }
}
