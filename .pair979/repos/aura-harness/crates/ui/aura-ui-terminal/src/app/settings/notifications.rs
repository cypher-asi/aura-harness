//! The Notifications area: how the UI gets the attention of a user who
//! looked away ([`AlertSettings`]). Changes last for the session; the
//! defaults still come from the `AURA_TUI_*` variables.

use super::super::shell::{on_off_row, PageRow, RowAction, Step};
use super::super::App;
use crate::alerts::AlertSettings;
use std::time::Duration;

/// The choices of how long a turn runs before it alerts, in seconds.
const NOTIFY_AFTER_SECS: [u64; 5] = [0, 10, 30, 60, 120];

/// `after` as the row shows it.
fn notify_after_text(after: Duration) -> String {
    match after.as_secs() {
        0 => "every turn".to_string(),
        secs => format!("{secs} s"),
    }
}

/// The choice `step` from `after`: the next longer or shorter one, the
/// ends wrapping around. A value set by the environment that is not one
/// of the choices steps to the nearest one past it.
fn step_notify_after(after: Duration, step: Step) -> Duration {
    let secs = after.as_secs();
    let count = NOTIFY_AFTER_SECS.len();
    let next = match step {
        Step::Next => NOTIFY_AFTER_SECS
            .iter()
            .position(|&choice| choice > secs)
            .unwrap_or(0),
        Step::Back => NOTIFY_AFTER_SECS
            .iter()
            .rposition(|&choice| choice < secs)
            .unwrap_or(count - 1),
    };
    Duration::from_secs(NOTIFY_AFTER_SECS[next])
}

impl App {
    pub(super) fn notification_rows(&self) -> Vec<PageRow> {
        let alerts = self.ticks.alert_settings;
        vec![
            PageRow::heading("When a long turn ends or an approval waits"),
            on_off_row("Terminal bell", alerts.bell, RowAction::Bell),
            on_off_row(
                "Desktop notifications",
                alerts.desktop,
                RowAction::DesktopNotify,
            ),
            PageRow::control(
                "Alert after",
                notify_after_text(alerts.notify_after),
                RowAction::NotifyAfter,
            ),
        ]
    }

    /// Change the alert setting `action` stands for.
    pub(super) fn step_alerts(&mut self, action: RowAction, step: Step) {
        let alerts: &mut AlertSettings = &mut self.ticks.alert_settings;
        match action {
            RowAction::Bell => alerts.bell = !alerts.bell,
            RowAction::DesktopNotify => alerts.desktop = !alerts.desktop,
            RowAction::NotifyAfter => {
                alerts.notify_after = step_notify_after(alerts.notify_after, step);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alert_after_steps_through_the_choices_and_wraps() {
        let secs = |s| Duration::from_secs(s);
        let cases = [
            (0, Step::Next, 10),
            (10, Step::Next, 30),
            (120, Step::Next, 0),
            (0, Step::Back, 120),
            (30, Step::Back, 10),
            // From the environment, between choices.
            (45, Step::Next, 60),
            (45, Step::Back, 30),
        ];
        for (from, step, to) in cases {
            assert_eq!(
                step_notify_after(secs(from), step),
                secs(to),
                "{from} {step:?}"
            );
        }
    }
}
