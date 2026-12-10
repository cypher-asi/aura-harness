//! Where the app reaches aura-api, the backend Aura API
//! (`repos/aura-api`): the hosted service that holds the server-side
//! secrets, such as the Vercel Blob token chat attachments and synced
//! notes are kept with. The app calls it with the signed-in user's zID token
//! and holds no secret of its own for it.
//!
//! aura-api is deployed at [`DEFAULT_AURA_API_URL`]. Notes sync, chat
//! attachment uploads and the phone link's device relay reach it there
//! unless [`AURA_API_URL`] says otherwise ([`aura_api_origin`]). The
//! default is the hosted service's own domain, so the user's zID token
//! only ever goes to aura-api.
//!
//! Like [`crate::gateway_env`], this stays outside
//! [`crate::ENV_VAR_NAMES`]: its readers take it here.

/// aura-api's origin, `https://host[:port]`: the deployment's domain
/// (`repos/aura-api/README.md`, "Deploying on Vercel").
pub const AURA_API_URL: &str = "AURA_API_URL";

/// Where aura-api is deployed.
pub const DEFAULT_AURA_API_URL: &str = "https://api.aura.ai";

/// aura-api's origin: [`AURA_API_URL`] when set to something other than
/// blanks (trimmed), else `None`.
#[must_use]
pub fn aura_api_url() -> Option<String> {
    url_from(|name| std::env::var(name).ok())
}

/// aura-api's origin: [`AURA_API_URL`] when set to something other than
/// blanks (trimmed, without a trailing `/`), else
/// [`DEFAULT_AURA_API_URL`].
#[must_use]
pub fn aura_api_origin() -> String {
    origin_from(|name| std::env::var(name).ok())
}

fn url_from(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    lookup(AURA_API_URL)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn origin_from(lookup: impl Fn(&str) -> Option<String>) -> String {
    url_from(lookup)
        .map(|url| url.trim_end_matches('/').to_string())
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| DEFAULT_AURA_API_URL.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_url_wins_and_unset_or_blank_is_none() {
        assert_eq!(url_from(|_| None), None);
        assert_eq!(url_from(|_| Some("  ".to_string())), None);
        assert_eq!(
            url_from(|_| Some(" http://127.0.0.1:8080 ".to_string())),
            Some("http://127.0.0.1:8080".to_string())
        );
    }

    #[test]
    fn the_origin_falls_back_to_the_deployment() {
        assert_eq!(origin_from(|_| None), DEFAULT_AURA_API_URL);
        assert_eq!(origin_from(|_| Some(" ".to_string())), DEFAULT_AURA_API_URL);
        assert_eq!(
            origin_from(|_| Some("http://127.0.0.1:8080//".to_string())),
            "http://127.0.0.1:8080"
        );
    }
}
