//! The user at `aura cloud activate`'s review: what the run names is
//! printed, then `--yes` confirms it unasked, or the user answers a
//! prompt at a terminal. With neither, the run stops before anything is
//! made.

use std::io::{BufRead, IsTerminal, Write};

use aura_engine_cloud::hub_host::activate::{ConfirmExposure, Exposure};

/// Why a run with no terminal to ask at and no `--yes` stops.
pub const NO_TERMINAL: &str = "nobody to ask: stdin isn't a terminal. Read the list above and run \
     `aura cloud activate --yes` to confirm it in a script";

/// Why a run the user didn't confirm stops.
pub const DECLINED: &str = "you didn't confirm";

/// The user at a terminal, or `--yes`.
#[derive(Debug, Clone, Copy)]
pub struct TerminalConfirm {
    /// Confirm without asking (`--yes`).
    pub yes: bool,
}

#[async_trait::async_trait]
impl ConfirmExposure for TerminalConfirm {
    async fn confirm(&self, exposure: &Exposure) -> Result<(), String> {
        println!("{}", exposure.describe());
        if self.yes {
            println!("Confirmed with --yes.");
            return Ok(());
        }
        if !std::io::stdin().is_terminal() {
            return Err(NO_TERMINAL.to_string());
        }
        let answer = tokio::task::spawn_blocking(ask)
            .await
            .map_err(|err| format!("the prompt stopped: {err}"))?
            .map_err(|err| format!("reading your answer: {err}"))?;
        if confirms(&answer) {
            Ok(())
        } else {
            Err(DECLINED.to_string())
        }
    }
}

/// Ask on the terminal; the line answered.
fn ask() -> std::io::Result<String> {
    print!("Make your cloud hub anyway? [y/N] ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line)
}

/// Whether `answer` says yes: `y` or `yes`, in any case. Anything else,
/// an empty line included, is no.
#[must_use]
pub fn confirms(answer: &str) -> bool {
    matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_yes_confirms() {
        for yes in ["y", "Y", "yes", " YES \n"] {
            assert!(confirms(yes), "{yes:?}");
        }
        for no in ["", "\n", "n", "no", "yess", "sure"] {
            assert!(!confirms(no), "{no:?}");
        }
    }

    #[tokio::test]
    async fn yes_confirms_without_asking() {
        let exposure = Exposure::default();
        let yes = TerminalConfirm { yes: true };
        assert_eq!(yes.confirm(&exposure).await, Ok(()));
    }
}
