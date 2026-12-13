//! Cargo's progress bar, drawn on a pipe when the build runs with
//! [`PROGRESS_ENV`]: `Building [=====>  ] 1180/1210: librocksdb-sys(build)`.
//! It names what cargo is still building, which its `Compiling` lines
//! don't: through a long C++ build script or link cargo prints nothing
//! else, and the progress log then says what it waits on.

/// Shell that makes cargo draw its progress bar on a pipe too, wide
/// enough to name several units. Output only: no build input changes.
pub(in crate::snapshots) const PROGRESS_ENV: &str =
    "export CARGO_TERM_PROGRESS_WHEN=always CARGO_TERM_PROGRESS_WIDTH=200; ";

/// What cargo's bar last showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::snapshots) struct CargoBar {
    /// Units built of the workspace's total: `1180/1210`.
    pub(in crate::snapshots) units: String,
    /// The units building now: `librocksdb-sys(build), aura-app`.
    pub(in crate::snapshots) running: String,
}

impl CargoBar {
    /// `drawn` read as cargo's bar; `None` when it is something else.
    pub(in crate::snapshots) fn parse(drawn: &str) -> Option<Self> {
        let rest = drawn.trim_start().strip_prefix("Building [")?;
        let (_, after) = rest.split_once("] ")?;
        let (units, running) = after.split_once(": ").unwrap_or((after, ""));
        let units = units.trim();
        let is_count = units
            .split_once('/')
            .is_some_and(|(done, total)| is_number(done) && is_number(total));
        is_count.then(|| Self {
            units: units.to_string(),
            running: running.trim().to_string(),
        })
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_bars_are_read() {
        let cases = [
            (
                "    Building [=======>   ] 1180/1210: librocksdb-sys(build), aura-app",
                Some(("1180/1210", "librocksdb-sys(build), aura-app")),
            ),
            (
                "Building [                           ] 0/191: proc-macro2(build.rs), libc(b…",
                Some(("0/191", "proc-macro2(build.rs), libc(b…")),
            ),
            ("    Building [====] 7/7", Some(("7/7", ""))),
            ("   Compiling aura v0.1.0", None),
            ("    Building [===] lots: x", None),
            ("Downloaded 3 crates", None),
        ];
        for (drawn, want) in cases {
            let got = CargoBar::parse(drawn);
            let want = want.map(|(units, running)| CargoBar {
                units: units.into(),
                running: running.into(),
            });
            assert_eq!(got, want, "{drawn:?}");
        }
    }
}
