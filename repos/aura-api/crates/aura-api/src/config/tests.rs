use super::*;
use std::collections::HashMap;

const DB: (&str, &str) = (
    "DATABASE_URL",
    "postgres://app:s3cret-pw@db.example:5432/aura",
);

fn config(vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let vars: HashMap<String, String> = vars
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    Config::from_lookup(move |name| vars.get(name).cloned())
}

#[test]
fn defaults_need_only_the_database() {
    let config = config(&[DB]).unwrap();
    assert_eq!(config.listen, "0.0.0.0:8080".parse().unwrap());
    assert_eq!(config.request_timeout, Duration::from_secs(30));
    assert_eq!(config.zauth.url, DEFAULT_ZAUTH_URL);
    assert_eq!(config.zauth.issuer, DEFAULT_ZAUTH_ISSUER);
    assert_eq!(config.zauth.audience, DEFAULT_ZAUTH_AUDIENCE);
    assert_eq!(config.zauth.timeout, Duration::from_secs(10));
    assert_eq!(config.zauth.jwks_cache, Duration::from_secs(600));
    assert_eq!(config.auth.cache_ttl, Duration::from_secs(60));
    assert!(config.auth.cors_origins.is_empty());
    assert!(config.resend.is_none());
    assert!(config.blob.is_none());
}

#[test]
fn the_blob_timeout_has_a_default_and_a_range() {
    let token = ("BLOB_READ_WRITE_TOKEN", "vercel_blob_rw_Store01_secret");
    let blob = config(&[DB, token]).unwrap().blob.unwrap();
    assert_eq!(blob.timeout, Duration::from_secs(30));
    for (raw, ok) in [("1", true), ("300", true), ("0", false), ("301", false)] {
        let result = config(&[DB, token, ("AURA_API_BLOB_TIMEOUT_SECS", raw)]);
        assert_eq!(result.is_ok(), ok, "{raw}");
    }
}

#[test]
fn without_a_database_it_names_the_variable() {
    let err = config(&[]).unwrap_err();
    assert!(err.to_string().contains("DATABASE_URL"), "{err}");
}

#[test]
fn every_setting_is_read() {
    let config = config(&[
        DB,
        ("PORT", "10000"),
        ("AURA_API_REQUEST_TIMEOUT_SECS", "5"),
        ("ZAUTH_URL", "http://127.0.0.1:3000/"),
        ("ZAUTH_ISSUER", "https://zid.example"),
        ("ZAUTH_AUDIENCE", "aura"),
        ("ZAUTH_TIMEOUT_SECS", "3"),
        ("ZAUTH_JWKS_CACHE_SECS", "120"),
        ("AURA_API_AUTH_CACHE_SECS", "0"),
        ("CORS_ORIGINS", "https://app.aura.ai, http://localhost:5173"),
        ("RESEND_API_KEY", "re_key"),
        ("RESEND_FROM", "Aura <noreply@aura.ai>"),
        ("BLOB_READ_WRITE_TOKEN", "vercel_blob_rw_Store01_secret"),
        ("AURA_API_BLOB_TIMEOUT_SECS", "7"),
        ("AURA_DB_MAX_CONNECTIONS", "4"),
    ])
    .unwrap();
    assert_eq!(config.listen, "0.0.0.0:10000".parse().unwrap());
    assert_eq!(config.request_timeout, Duration::from_secs(5));
    assert_eq!(config.zauth.url, "http://127.0.0.1:3000");
    assert_eq!(config.zauth.issuer, "https://zid.example");
    assert_eq!(config.zauth.audience, "aura");
    assert_eq!(config.zauth.timeout, Duration::from_secs(3));
    assert_eq!(config.zauth.jwks_cache, Duration::from_secs(120));
    assert_eq!(config.auth.cache_ttl, Duration::ZERO);
    assert_eq!(
        config.auth.cors_origins,
        ["https://app.aura.ai", "http://localhost:5173"]
    );
    let resend = config.resend.unwrap();
    assert_eq!(resend.api_key.expose(), "re_key");
    assert_eq!(resend.from, "Aura <noreply@aura.ai>");
    let blob = config.blob.unwrap();
    assert_eq!(
        blob.read_write_token.expose(),
        "vercel_blob_rw_Store01_secret"
    );
    assert_eq!(blob.store_id, "Store01");
    assert_eq!(blob.timeout, Duration::from_secs(7));
    assert_eq!(config.database.max_connections, 4);
}

#[test]
fn listen_overrides_port() {
    let config = config(&[DB, ("PORT", "1"), ("AURA_API_LISTEN", "127.0.0.1:9000")]).unwrap();
    assert_eq!(config.listen, "127.0.0.1:9000".parse().unwrap());
}

#[test]
fn a_bad_value_names_its_variable_not_its_value() {
    for (var, value) in [
        ("PORT", "eighty"),
        ("AURA_API_LISTEN", "nowhere"),
        ("AURA_API_REQUEST_TIMEOUT_SECS", "9999"),
        ("ZAUTH_URL", "http://zauth.example"),
        ("ZAUTH_URL", "https://user:pw@zauth.example"),
        ("ZAUTH_URL", "https://zauth.example/v1?x=1"),
        ("ZAUTH_TIMEOUT_SECS", "-1"),
        ("ZAUTH_JWKS_CACHE_SECS", "5"),
        ("AURA_API_AUTH_CACHE_SECS", "86400"),
        ("CORS_ORIGINS", "not a url"),
        ("AURA_DB_MAX_CONNECTIONS", "lots"),
        ("AURA_API_BLOB_TIMEOUT_SECS", "9999"),
        ("BLOB_READ_WRITE_TOKEN", "vercel_blob_rw_x"),
        ("BLOB_READ_WRITE_TOKEN", "not-a-blob-token"),
    ] {
        let err = config(&[DB, (var, value)]).unwrap_err();
        let text = err.to_string();
        assert!(text.contains(var), "{var}: {text}");
        assert!(!text.contains(value), "{var}: {text}");
        assert!(!text.contains("s3cret-pw"), "{var}: {text}");
    }
}

#[test]
fn resend_needs_both_its_variables() {
    for (set, missing) in [
        (("RESEND_API_KEY", "re_key"), "RESEND_FROM"),
        (("RESEND_FROM", "noreply@aura.ai"), "RESEND_API_KEY"),
    ] {
        let err = config(&[DB, set]).unwrap_err();
        assert!(err.to_string().contains(missing), "{err}");
        assert!(!err.to_string().contains("re_key"), "{err}");
    }
}

#[test]
fn debug_output_shows_no_secret() {
    let config = config(&[
        DB,
        ("RESEND_API_KEY", "re_live_key"),
        ("RESEND_FROM", "noreply@aura.ai"),
        ("BLOB_READ_WRITE_TOKEN", "vercel_blob_rw_Store01_hush-hush"),
    ])
    .unwrap();
    let shown = format!("{config:?}");
    for secret in ["s3cret-pw", "re_live_key", "hush-hush"] {
        assert!(!shown.contains(secret), "{shown}");
    }
}

#[test]
fn the_github_app_needs_all_four_variables() {
    assert!(config(&[DB]).unwrap().github.is_none());
    let pem = include_str!("../github/test_key.pem");
    let one_line = pem.replace('\n', "\\n");
    let all = [
        ("AURA_API_GITHUB_APP_ID", "12345"),
        ("AURA_API_GITHUB_APP_PRIVATE_KEY", one_line.as_str()),
        ("AURA_API_GITHUB_CLIENT_ID", "Iv1.client"),
        ("AURA_API_GITHUB_CLIENT_SECRET", "gh-client-hush"),
    ];
    let mut vars = vec![DB];
    vars.extend(all);
    let github = config(&vars).unwrap().github.unwrap();
    assert_eq!(github.app_id, 12345);
    assert_eq!(github.private_key.expose().trim(), pem.trim());
    assert_eq!(github.client_id, "Iv1.client");
    assert_eq!(github.client_secret.expose(), "gh-client-hush");
    let shown = format!("{github:?}");
    assert!(!shown.contains("gh-client-hush") && !shown.contains("PRIVATE KEY"));
    for skip in 0..all.len() {
        let mut vars = vec![DB];
        vars.extend(
            all.iter()
                .enumerate()
                .filter(|(i, _)| *i != skip)
                .map(|(_, v)| *v),
        );
        let err = config(&vars).unwrap_err().to_string();
        assert!(err.contains(all[skip].0), "{err}");
        assert!(!err.contains("gh-client-hush"), "{err}");
    }
    for (var, bad) in [
        ("AURA_API_GITHUB_APP_ID", "cypher"),
        ("AURA_API_GITHUB_APP_PRIVATE_KEY", "not a key"),
    ] {
        let mut vars = vec![DB];
        vars.extend(all.iter().filter(|(name, _)| *name != var).copied());
        vars.push((var, bad));
        let err = config(&vars).unwrap_err().to_string();
        assert!(err.contains(var) && !err.contains(bad), "{err}");
    }
}

/// `.env.example` lists every variable aura-api reads, and only names:
/// no line gives a value.
#[test]
fn env_example_lists_every_variable_by_name_only() {
    let example = include_str!("../../../../.env.example");
    let lines: Vec<&str> = example
        .lines()
        .map(|line| line.trim().trim_start_matches('#').trim())
        .filter(|line| line.contains('=') && !line.contains(' '))
        .collect();
    for var in ENV_VARS {
        assert!(
            lines.contains(&format!("{var}=").as_str()),
            "{var} missing from .env.example"
        );
    }
    for line in example.lines().filter(|l| !l.trim_start().starts_with('#')) {
        if let Some((_, value)) = line.split_once('=') {
            assert!(value.trim().is_empty(), "a value in .env.example: {line}");
        }
    }
}

#[test]
fn a_blob_token_names_its_store() {
    assert_eq!(
        blob::store_id("vercel_blob_rw_Store01_secret"),
        Some("Store01")
    );
    assert_eq!(blob::store_id("vercel_blob_rw_a_b_c"), Some("a"));
    let long = format!("vercel_blob_rw_{}_s", "a".repeat(63));
    assert!(blob::store_id(&long).is_some());
    let too_long = format!("vercel_blob_rw_{}_s", "a".repeat(64));
    for bad in [
        "vercel_blob_rw_x",
        "vercel_blob_rw_secret",
        "vercel_blob_rw__secret",
        "vercel_blob_rw_Store01_",
        "vercel_blob_rw_St-re_secret",
        "vercel_blob_rw_Store01_sec ret",
        "vercel_blob_rw_Store01_s\u{e9}cret",
        "vercel_blob_ro_Store01_secret",
        "Store01_secret",
        too_long.as_str(),
    ] {
        assert_eq!(blob::store_id(bad), None, "{bad}");
    }
}

const NEON_POOLED: &str = "postgresql://neondb_owner:pw@ep-cool-name-a1b2-pooler.us-east-1.aws.neon.tech/neondb?sslmode=require";
const NEON_DIRECT: &str =
    "postgresql://neondb_owner:pw@ep-cool-name-a1b2.us-east-1.aws.neon.tech/neondb?sslmode=require";

#[test]
fn neon_s_pooler_is_taken_out_of_the_host_only() {
    assert_eq!(
        migrations::without_pooler(NEON_POOLED).as_deref(),
        Some(NEON_DIRECT)
    );
    assert_eq!(
        migrations::without_pooler("postgres://ep-x-pooler.eu.aws.neon.tech:5432/db").as_deref(),
        Some("postgres://ep-x.eu.aws.neon.tech:5432/db")
    );
    for kept in [
        // Not Neon's host, a password or database named like it, no label.
        "postgres://u:p@db-pooler.example.com/aura",
        "postgres://u:x-pooler.y@ep-x.eu.aws.neon.tech/db",
        "postgres://u:p@ep-x.eu.aws.neon.tech/ep-pooler.neon.tech",
        "postgres://u:p@-pooler.eu.aws.neon.tech/db",
        "postgres://u:p@localhost/db",
    ] {
        assert_eq!(migrations::without_pooler(kept), None, "{kept}");
    }
}

#[test]
fn migrations_run_over_one_direct_connection() {
    let pooled = config(&[("DATABASE_URL", NEON_POOLED)]).unwrap();
    assert!(pooled.database.url.redacted().contains("-pooler."));
    assert_eq!(
        pooled.migrations.url.redacted(),
        "postgresql://***@ep-cool-name-a1b2.us-east-1.aws.neon.tech/neondb"
    );
    assert_eq!(pooled.migrations.max_connections, 1);
    assert_eq!(
        pooled.migrations.statement_timeout,
        pooled.database.statement_timeout
    );

    let unpooled = (
        "DATABASE_URL_UNPOOLED",
        "postgres://u:p@direct.example/aura",
    );
    let chosen = config(&[("DATABASE_URL", NEON_POOLED), unpooled]).unwrap();
    assert_eq!(
        chosen.migrations.url.redacted(),
        "postgres://***@direct.example/aura"
    );

    let plain = config(&[DB]).unwrap();
    assert_eq!(
        plain.migrations.url.redacted(),
        plain.database.url.redacted()
    );

    let bad = config(&[DB, ("DATABASE_URL_UNPOOLED", "mysql://u:secret@h/d")]).unwrap_err();
    assert!(bad.to_string().contains("DATABASE_URL_UNPOOLED"), "{bad}");
    assert!(!bad.to_string().contains("secret"), "{bad}");
}
