//! The environment the shells and commands this process starts for an
//! agent or a terminal begin with: the variables of this process named
//! below, never all of them. The node's own environment holds its auth
//! token, model keys and whatever a `.env` file loaded, which a command
//! must not be able to read.
//!
//! Each caller then sets what it means to pass on top: terminal and
//! colour settings, the run's tags and scratch folders, the cloud build
//! and vault settings.
//!
//! ## Invariants
//!
//! - A name that says it holds a secret ([`SECRET_MARKERS`]) is never
//!   passed, even under an allowed prefix (`CARGO_REGISTRY_TOKEN`).
//! - Names compare without case, as Windows reads them.

use portable_pty::CommandBuilder;
use std::ffi::{OsStr, OsString};

/// Variables passed through by name.
const INHERITED: &[&str] = &[
    // What every program expects.
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "COLORTERM",
    "LANG",
    "LANGUAGE",
    "TZ",
    "TMPDIR",
    "TMP",
    "TEMP",
    "EDITOR",
    "VISUAL",
    // The desktop session.
    "XDG_RUNTIME_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_CONFIG_DIRS",
    "XDG_DATA_DIRS",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    // Proxies and certificate bundles, without which nothing downloads
    // behind a company proxy.
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    // Rust and C builds, besides `CARGO_*` and `RUSTUP_*`; a cloud
    // machine links with mold through `RUSTFLAGS`.
    "RUSTFLAGS",
    "RUSTDOCFLAGS",
    "RUSTC",
    "RUSTC_WRAPPER",
    "RUST_BACKTRACE",
    "SCCACHE_DIR",
    "CC",
    "CXX",
    "AR",
    "PKG_CONFIG_PATH",
    "LD_LIBRARY_PATH",
    // Node, Python, Go and the JVM: version managers and caches.
    "NVM_DIR",
    "NVM_BIN",
    "NVM_INC",
    "VOLTA_HOME",
    "FNM_DIR",
    "PNPM_HOME",
    "BUN_INSTALL",
    "DENO_DIR",
    "COREPACK_HOME",
    "npm_config_cache",
    "npm_config_store_dir",
    "npm_config_prefix",
    "YARN_CACHE_FOLDER",
    "BUN_INSTALL_CACHE_DIR",
    "PYENV_ROOT",
    "VIRTUAL_ENV",
    "CONDA_PREFIX",
    "PIP_CACHE_DIR",
    "UV_CACHE_DIR",
    "GOPATH",
    "GOROOT",
    "GOBIN",
    "GOCACHE",
    "GOMODCACHE",
    "GOFLAGS",
    "JAVA_HOME",
    "GRADLE_USER_HOME",
    // Who commits.
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    // Windows.
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "USERPROFILE",
    "USERNAME",
    "USERDOMAIN",
    "COMPUTERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "CommonProgramFiles",
    "CommonProgramFiles(x86)",
    "CommonProgramW6432",
    "ALLUSERSPROFILE",
    "PUBLIC",
    "OS",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
    "PROCESSOR_IDENTIFIER",
    "PSModulePath",
];

/// Prefixes of the variables passed through: the locale, and Cargo's and
/// rustup's settings (a cloud machine's `CARGO_TARGET_DIR` and
/// `CARGO_BUILD_JOBS` among them).
const INHERITED_PREFIXES: &[&str] = &["LC_", "CARGO_", "RUSTUP_"];

/// Words in a name that mark its value a secret.
const SECRET_MARKERS: &[&str] = &["TOKEN", "SECRET", "PASSWORD", "CREDENTIAL", "KEY"];

/// Whether a child may inherit the variable `name` from this process.
#[must_use]
pub fn is_inherited(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let upper = name.to_ascii_uppercase();
    if SECRET_MARKERS.iter().any(|marker| upper.contains(marker)) {
        return false;
    }
    INHERITED
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(name))
        || INHERITED_PREFIXES
            .iter()
            .any(|prefix| upper.starts_with(prefix))
}

/// This process's variables a child may inherit.
#[must_use]
pub fn inherited() -> Vec<(OsString, OsString)> {
    inherited_from(std::env::vars_os())
}

fn inherited_from(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    vars.into_iter()
        .filter(|(name, _)| is_inherited(name))
        .collect()
}

/// Start `cmd` with [`inherited`] in place of this process's whole
/// environment. Call it before setting any variable of the command's own.
pub fn restrict(cmd: &mut std::process::Command) {
    restrict_to(cmd, std::env::vars_os());
}

fn restrict_to(
    cmd: &mut std::process::Command,
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) {
    cmd.env_clear().envs(inherited_from(vars));
}

/// [`restrict`] for a command run in a pseudo-terminal.
pub fn restrict_pty(builder: &mut CommandBuilder) {
    restrict_pty_to(builder, std::env::vars_os());
}

fn restrict_pty_to(
    builder: &mut CommandBuilder,
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) {
    builder.env_clear();
    for (name, value) in inherited_from(vars) {
        builder.env(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node_env() -> Vec<(OsString, OsString)> {
        [
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/home/aura"),
            ("LC_ALL", "C.UTF-8"),
            ("CARGO_HOME", "/home/aura/.cargo"),
            ("CARGO_TARGET_DIR", "/workspace/target"),
            ("RUSTFLAGS", "-C link-arg=-fuse-ld=mold"),
            ("AURA_NODE_AUTH_TOKEN", "node-secret"),
            ("ANTHROPIC_API_KEY", "sk-ant"),
            ("AURA_GATEWAY_JWT", "jwt"),
            ("GITHUB_TOKEN", "ghp"),
            ("CARGO_REGISTRY_TOKEN", "cio"),
            ("AWS_SECRET_ACCESS_KEY", "aws"),
            ("SSH_AUTH_SOCK", "/tmp/ssh.sock"),
            ("AURA_SUPERVISED", "1"),
        ]
        .into_iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect()
    }

    const KEPT: &[&str] = &[
        "PATH",
        "HOME",
        "LC_ALL",
        "CARGO_HOME",
        "CARGO_TARGET_DIR",
        "RUSTFLAGS",
    ];

    #[test]
    fn only_allowed_names_are_inherited_and_never_a_secret() {
        let names: Vec<OsString> = inherited_from(node_env())
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, KEPT.iter().map(OsString::from).collect::<Vec<_>>());
    }

    #[test]
    fn names_compare_without_case() {
        assert!(is_inherited(OsStr::new("Path")));
        assert!(is_inherited(OsStr::new("SYSTEMROOT")));
        assert!(is_inherited(OsStr::new("https_proxy")));
        assert!(!is_inherited(OsStr::new("aura_node_auth_token")));
        assert!(!is_inherited(OsStr::new("cargo_registries_x_token")));
    }

    #[cfg(unix)]
    #[test]
    fn a_command_does_not_inherit_the_nodes_token() {
        let mut cmd = std::process::Command::new("/usr/bin/env");
        restrict_to(&mut cmd, node_env());
        let output = cmd.output().expect("env runs");
        let printed = String::from_utf8_lossy(&output.stdout);
        let names: Vec<&str> = printed
            .lines()
            .filter_map(|line| line.split_once('=').map(|(name, _)| name))
            .collect();
        assert_eq!(names.len(), KEPT.len(), "{printed}");
        for name in KEPT {
            assert!(names.contains(name), "{name} missing from {printed}");
        }
        assert!(!printed.contains("node-secret"), "{printed}");
    }

    #[test]
    fn a_terminal_does_not_inherit_the_nodes_token() {
        let mut builder = CommandBuilder::new("sh");
        restrict_pty_to(&mut builder, node_env());
        assert_eq!(builder.get_env("AURA_NODE_AUTH_TOKEN"), None);
        assert_eq!(builder.get_env("ANTHROPIC_API_KEY"), None);
        assert_eq!(builder.get_env("SSH_AUTH_SOCK"), None);
        assert_eq!(builder.get_env("PATH"), Some(OsStr::new("/usr/bin:/bin")));
        assert_eq!(builder.iter_full_env_as_str().count(), KEPT.len());
    }

    #[test]
    fn a_restricted_command_holds_only_inherited_names() {
        let mut builder = CommandBuilder::new("sh");
        restrict_pty(&mut builder);
        for (name, _) in builder.iter_full_env_as_str() {
            assert!(is_inherited(OsStr::new(name)), "{name}");
        }
    }
}
