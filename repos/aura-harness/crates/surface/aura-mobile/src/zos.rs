//! Signing in to zOS with an email and password: the same two calls the
//! desktop's `aura-auth-zos` makes, without the harness's auth crates
//! (their server-side dependencies have no place on a phone).

use serde::Deserialize;
use std::time::Duration;
use zeroize::Zeroizing;

const ZOS_API_URL: &str = "https://zosapi.zero.tech";
const TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A zOS sign-in: the access token aura-api takes, and the name shown.
#[derive(Clone)]
pub struct Session {
    pub token: Zeroizing<String>,
    pub name: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Why signing in failed, in words for the sign-in screen.
#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    #[error("That email and password were not accepted.")]
    Refused,
    #[error("zOS could not be reached: {0}")]
    Unreachable(String),
}

#[derive(Deserialize)]
struct Login {
    #[serde(rename = "accessToken")]
    access_token: String,
}

#[derive(Deserialize)]
struct User {
    #[serde(rename = "primaryZID")]
    primary_zid: Option<String>,
    #[serde(rename = "profileSummary")]
    profile: Option<Profile>,
}

#[derive(Deserialize)]
struct Profile {
    #[serde(rename = "firstName")]
    first_name: Option<String>,
}

/// Sign in to zOS as `email`.
///
/// # Errors
/// [`SignInError::Refused`] for wrong credentials, else
/// [`SignInError::Unreachable`].
pub async fn sign_in(email: &str, password: &str) -> Result<Session, SignInError> {
    let http = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(unreachable)?;
    let response = http
        .post(format!("{ZOS_API_URL}/api/v2/accounts/login"))
        .json(&serde_json::json!({ "email": email, "password": password }))
        .send()
        .await
        .map_err(unreachable)?;
    if response.status().is_client_error() {
        return Err(SignInError::Refused);
    }
    let login: Login = response
        .error_for_status()
        .map_err(unreachable)?
        .json()
        .await
        .map_err(unreachable)?;
    let token = Zeroizing::new(login.access_token);
    let user: Option<User> = match http
        .get(format!("{ZOS_API_URL}/api/users/current"))
        .bearer_auth(token.as_str())
        .send()
        .await
    {
        Ok(response) => response.json().await.ok(),
        Err(_) => None,
    };
    Ok(Session {
        token,
        name: display_name(user.as_ref(), email),
    })
}

/// The first name, else the zID, else the email.
fn display_name(user: Option<&User>, email: &str) -> String {
    let first = user
        .and_then(|u| u.profile.as_ref())
        .and_then(|p| p.first_name.clone());
    let zid = user.and_then(|u| u.primary_zid.clone());
    first
        .or(zid)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| email.to_string())
}

fn unreachable(error: reqwest::Error) -> SignInError {
    SignInError::Unreachable(error.without_url().to_string())
}
