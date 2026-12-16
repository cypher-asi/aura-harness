//! Only a GitHub-signed token for this image and the publishing workflow authorizes registration.
//! Never use token-supplied key URLs; unavailable or rotated keys fail closed.
use super::{Error, Image};
use axum::http::{header::AUTHORIZATION, HeaderMap};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use serde::Deserialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ISSUER: &str = "https://token.actions.githubusercontent.com";
const JWKS: &str = "https://token.actions.githubusercontent.com/.well-known/jwks";
const WORKFLOW: &str = "cypher-asi/aura-harness/.github/workflows/ci.yml@refs/heads/main";

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
}

#[derive(Deserialize)]
struct Keys {
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kid: String,
    kty: String,
    alg: String,
    #[serde(rename = "use")]
    usage: String,
    n: String,
    e: String,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    exp: u64,
    nbf: u64,
    event_name: String,
    #[serde(rename = "ref")]
    git_ref: String,
    repository: String,
    repository_id: String,
    workflow_ref: String,
    job_workflow_ref: Option<String>,
    job_workflow_sha: Option<String>,
    sha: String,
    run_id: String,
    run_attempt: String,
}

impl Claims {
    fn matches(&self, image: &Image, now: u64) -> bool {
        self.iss == ISSUER
            && self.aud == format!("aura-image:{}:{}", image.build, image.sha256)
            && self.nbf <= now
            && now < self.exp
            && self.event_name == "push"
            && self.git_ref == "refs/heads/main"
            && self.repository == "cypher-asi/aura-harness"
            && self.repository_id == "1127937869"
            && self.workflow_ref == WORKFLOW
            // GitHub can report the calling workflow itself as the job
            // workflow. Never accept a different workflow or revision.
            && self.job_workflow_ref.as_deref().is_none_or(|job| job == WORKFLOW)
            && self.job_workflow_sha.as_ref().is_none_or(|sha| sha == &image.commit)
            && self.sha == image.commit
            && self.run_id == image.run_id
            && self.run_attempt == image.attempt
    }
}

async fn keys() -> Result<Keys, Error> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| Error::Fleet)?;
    let mut response = client.get(JWKS).send().await.map_err(|_| Error::Fleet)?;
    if !response.status().is_success() {
        return Err(Error::Fleet);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Fleet)? {
        if chunk.len() > 256 * 1024 - bytes.len() {
            return Err(Error::Fleet);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::Fleet)
}

fn decode(value: &str) -> Result<Vec<u8>, Error> {
    URL_SAFE_NO_PAD.decode(value).map_err(|_| Error::Fleet)
}

pub(super) async fn verify(headers: &HeaderMap, image: &Image) -> Result<(), Error> {
    let mut auth = headers.get_all(AUTHORIZATION).iter();
    let value = auth
        .next()
        .and_then(|h| h.to_str().ok())
        .ok_or(Error::Fleet)?;
    let (scheme, token) = value.split_once(' ').ok_or(Error::Fleet)?;
    if auth.next().is_some() || !scheme.eq_ignore_ascii_case("Bearer") || token.len() > 16384 {
        return Err(Error::Fleet);
    }
    let (signed, signature) = token.rsplit_once('.').ok_or(Error::Fleet)?;
    let (header, payload) = signed.split_once('.').ok_or(Error::Fleet)?;
    let header: Header = serde_json::from_slice(&decode(header)?).map_err(|_| Error::Fleet)?;
    if header.alg != "RS256" || header.kid.is_empty() {
        return Err(Error::Fleet);
    }
    let claims: Claims = serde_json::from_slice(&decode(payload)?).map_err(|_| Error::Fleet)?;
    let signature = decode(signature)?;
    let keys = keys().await?;
    let mut matches = keys.keys.iter().filter(|key| key.kid == header.kid);
    let key = matches.next().ok_or(Error::Fleet)?;
    if matches.next().is_some() || key.kty != "RSA" || key.alg != "RS256" || key.usage != "sig" {
        return Err(Error::Fleet);
    }
    RsaPublicKeyComponents {
        n: decode(&key.n)?,
        e: decode(&key.e)?,
    }
    .verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature)
    .map_err(|_| Error::Fleet)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Fleet)?
        .as_secs();
    claims.matches(image, now).then_some(()).ok_or(Error::Fleet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn image() -> Image {
        Image {
            build: "build".into(),
            sha256: "digest".into(),
            commit: "commit".into(),
            run_id: "123".into(),
            attempt: "2".into(),
        }
    }

    fn claims() -> serde_json::Value {
        json!({"iss": ISSUER, "aud":"aura-image:build:digest", "exp":20, "nbf":10,
            "event_name":"push", "ref":"refs/heads/main", "repository":"cypher-asi/aura-harness",
            "repository_id":"1127937869", "workflow_ref":WORKFLOW, "sha":"commit", "run_id":"123", "run_attempt":"2"})
    }

    #[test]
    fn job_can_name_only_the_same_workflow_at_the_same_commit() {
        let mut token = claims();
        token["job_workflow_ref"] = json!(WORKFLOW);
        token["job_workflow_sha"] = json!("commit");
        let signed: Claims = serde_json::from_value(token).unwrap();
        assert!(signed.matches(&image(), 15));
    }

    #[test]
    fn validity_window_includes_only_its_start() {
        let claims: Claims = serde_json::from_value(claims()).unwrap();
        for (now, expected) in [(9, false), (10, true), (19, true), (20, false)] {
            assert_eq!(claims.matches(&image(), now), expected);
        }
    }

    #[test]
    fn every_identity_and_artifact_binding_is_required() {
        for field in [
            "iss",
            "aud",
            "event_name",
            "ref",
            "repository",
            "repository_id",
            "workflow_ref",
            "job_workflow_ref",
            "job_workflow_sha",
            "sha",
            "run_id",
            "run_attempt",
        ] {
            let mut changed = claims();
            changed[field] = json!("other");
            let claims: Claims = serde_json::from_value(changed).unwrap();
            assert!(!claims.matches(&image(), 10), "accepted changed {field}");
        }
    }
}
