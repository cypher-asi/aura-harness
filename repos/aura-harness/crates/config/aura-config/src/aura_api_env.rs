//! Where the app reaches aura-api, the backend Aura API
//! (`repos/aura-api`): the hosted service that holds the server-side
//! secrets, such as the Vercel Blob token chat attachments are kept with.
//! The app calls it with the signed-in user's zOS token and holds no
//! secret of its own for it.
//!
//! There is no default address. aura-api is a Vercel deployment whose
//! domain is only known once it exists, and a guessed `*.vercel.app` host
//! may belong to someone else, who would then be sent the user's zOS
//! token. Without [`AURA_API_URL`] the app keeps attachments on this
//! computer only.
//!
//! Like [`crate::gateway_env`], this stays outside
//! [`crate::ENV_VAR_NAMES`]: its one reader (the upload store) takes it
//! here.

/// aura-api's origin, `https://host[:port]`: the deployment's domain
/// (`repos/aura-api/README.md`, "Deploying on Vercel").
pub const AURA_API_URL: &str = "AURA_API_URL";

/// aura-api's origin: [`AURA_API_URL`] when set to something other than
/// blanks (trimmed), else `None`.
#[must_use]
pub fn aura_api_url() -> Option<String> {
    url_from(|name| std::env::var(name).ok())
}

fn url_from(lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    lookup(AURA_API_URL)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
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
}
