//! Which file names look like private keys or credentials.
//!
//! This is a name heuristic, defense in depth next to `.gitignore` and the
//! `.env` handling in [`super::is_denied`]: it never reads a file, so a
//! secret under an innocent name passes and an innocent file under a
//! secret-looking name is caught. Only the last component counts, compared
//! without ASCII case.
//!
//! A name looks like a secret when it is
//! - one of [`SECRET_NAMES`] (SSH private keys, `.netrc`, `.npmrc`,
//!   `credentials.json`, `kubeconfig` and the like), or
//! - `secrets.*` or `.secrets*` (`secrets.yaml`, `.secrets.toml`), unless
//!   its extension is one of [`SOURCE_EXTENSIONS`], so `secrets.rs` or
//!   `secrets.md`, named after the concept, pass, or
//! - `*.<ext>` for an ext in [`SECRET_EXTENSIONS`] (`.pem`, `.key`, `.p12`
//!   and other key stores).
//!
//! Public keys (`id_rsa.pub`) are not secrets.

use std::path::Path;

/// Whole file names (lowercase) of private keys and credential files.
const SECRET_NAMES: &[&str] = &[
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_ecdsa_sk",
    "id_ed25519_sk",
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    ".htpasswd",
    ".pgpass",
    "credentials",
    "credentials.json",
    "credentials.toml",
    ".dockercfg",
    "kubeconfig",
    "service-account.json",
];

/// Extensions (lowercase, without the dot) of keys, certificates with
/// keys, key stores, VPN profiles and password vaults.
const SECRET_EXTENSIONS: &[&str] = &[
    "pem", "key", "p12", "pfx", "jks", "keystore", "ppk", "ovpn", "kdbx", "age",
];

/// Extensions (lowercase, without the dot) of source and documentation
/// files, which a `secrets.*` name doesn't make secret.
const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "py", "go", "md", "txt", "html", "css",
];

/// Whether `path`'s file name looks like a private key or credential file
/// (see the module docs for the list).
#[must_use]
pub fn is_secret_name(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy().to_ascii_lowercase();
    if SECRET_NAMES.contains(&name.as_str()) {
        return true;
    }
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    if extension.is_some_and(|extension| SOURCE_EXTENSIONS.contains(&extension)) {
        return false;
    }
    if name.starts_with("secrets.") || name.starts_with(".secrets") {
        return true;
    }
    extension.is_some_and(|extension| SECRET_EXTENSIONS.contains(&extension))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_and_credential_names_are_secret() {
        for name in [
            "id_rsa",
            "deploy/id_rsa",
            "home/.ssh/ID_ED25519",
            "id_ecdsa_sk",
            ".netrc",
            "_netrc",
            ".npmrc",
            ".pypirc",
            ".git-credentials",
            ".htpasswd",
            ".pgpass",
            ".aws/credentials",
            "Credentials.json",
            "credentials.toml",
            ".dockercfg",
            "kubeconfig",
            "gcp/service-account.json",
            "secrets.json",
            "config/secrets.yaml",
            "secrets.toml",
            ".secrets",
            ".secrets.toml",
            "prod.pem",
            "keys/server.KEY",
            "cert.p12",
            "cert.pfx",
            "release.jks",
            "android.keystore",
            "putty.ppk",
            "office.ovpn",
            "vault.kdbx",
            "backup.age",
        ] {
            assert!(
                is_secret_name(Path::new(name)),
                "{name} looks like a secret"
            );
        }
    }

    #[test]
    fn source_docs_and_public_keys_are_not_secret() {
        for name in [
            "id_rsa.pub",
            ".ssh/id_ed25519.pub",
            "src/secrets.rs",
            "secrets.ts",
            "secrets.tsx",
            "secrets.js",
            "secrets.py",
            "secrets.go",
            "docs/secrets.md",
            "SECRETS.MD",
            "secrets.txt",
            "keys.html",
            "key.css",
            "src/key.rs",
            "monkey",
            "credentials.rs",
            "my_credentials",
            "README.md",
            ".env.example",
            "",
        ] {
            assert!(!is_secret_name(Path::new(name)), "{name} is not a secret");
        }
    }
}
