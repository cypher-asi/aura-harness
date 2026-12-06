//! The exported environment of the user's terminal, carried from one
//! line to the next.
//!
//! Each line the user types runs in a shell of its own
//! ([`super::user_terminal`]). After the line that shell writes its
//! exported variables with `env -0`; the next line's shell starts with
//! exactly those, so `export`, `unset` and `OLDPWD` (`cd -`) carry over.
//!
//! The variables may hold secrets (tokens the user exported): a
//! [`ShellEnv`] stays in memory, and its `Debug` shows no values.

use portable_pty::CommandBuilder;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

/// Variables each shell sets for itself, which the next one must not
/// inherit: the nesting depth, the last command, and the files the
/// wrapper script writes to.
const NOT_CARRIED: &[&str] = &[
    "SHLVL",
    "_",
    super::user_terminal::CWD_FILE_VAR,
    super::user_terminal::ENV_FILE_VAR,
];

/// The exported variables a terminal's shell ended a line with.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct ShellEnv {
    vars: BTreeMap<OsString, OsString>,
}

impl std::fmt::Debug for ShellEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Values may be secrets.
        write!(f, "ShellEnv({} variables)", self.vars.len())
    }
}

impl ShellEnv {
    /// The variables in `bytes`, the output of `env -0`: `KEY=VALUE`
    /// entries, each ended by a NUL. `None` when it holds none, as when
    /// the shell never wrote it.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let vars: BTreeMap<OsString, OsString> = bytes
            .split(|byte| *byte == 0)
            .filter_map(|entry| {
                let at = entry.iter().position(|byte| *byte == b'=')?;
                let (key, value) = (&entry[..at], &entry[at + 1..]);
                (!key.is_empty()).then(|| (os_string(key), os_string(value)))
            })
            .filter(|(key, _)| !NOT_CARRIED.iter().any(|name| key == OsStr::new(name)))
            .collect();
        (!vars.is_empty()).then_some(Self { vars })
    }

    /// The value of `key`, when it is exported.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&OsStr> {
        self.vars.get(OsStr::new(key)).map(OsString::as_os_str)
    }

    /// Give `builder` these variables and no others.
    pub(super) fn apply(&self, builder: &mut CommandBuilder) {
        builder.env_clear();
        for (key, value) in &self.vars {
            builder.env(key, value);
        }
    }
}

#[cfg(unix)]
fn os_string(bytes: &[u8]) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(bytes.to_vec())
}

#[cfg(not(unix))]
fn os_string(bytes: &[u8]) -> OsString {
    String::from_utf8_lossy(bytes).into_owned().into()
}

#[cfg(test)]
mod tests {
    use super::ShellEnv;
    use std::ffi::OsStr;

    #[test]
    fn env_output_is_read_and_the_shells_own_variables_are_left_out() {
        let bytes = b"FOO=bar\0EMPTY=\0EQ=a=b\0MULTI=one\ntwo\0SHLVL=2\0_=/usr/bin/env\0\
AURA_TERMINAL_CWD_FILE=/tmp/x\0AURA_TERMINAL_ENV_FILE=/tmp/y\0=odd\0noequals\0";
        let env = ShellEnv::parse(bytes).unwrap();
        let cases = [
            ("FOO", Some("bar")),
            ("EMPTY", Some("")),
            ("EQ", Some("a=b")),
            ("MULTI", Some("one\ntwo")),
            ("SHLVL", None),
            ("_", None),
            ("AURA_TERMINAL_CWD_FILE", None),
            ("AURA_TERMINAL_ENV_FILE", None),
            ("noequals", None),
        ];
        for (key, value) in cases {
            assert_eq!(env.get(key), value.map(OsStr::new), "{key}");
        }
    }

    #[test]
    fn nothing_written_is_no_environment() {
        assert_eq!(ShellEnv::parse(b""), None);
        assert_eq!(ShellEnv::parse(b"SHLVL=1\0"), None);
    }

    #[test]
    fn debug_shows_no_values() {
        let env = ShellEnv::parse(b"TOKEN=hunter2\0").unwrap();
        assert_eq!(format!("{env:?}"), "ShellEnv(1 variables)");
    }
}
