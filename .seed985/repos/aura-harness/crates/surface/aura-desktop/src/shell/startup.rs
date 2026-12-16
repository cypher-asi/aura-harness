//! What the window opens with: the tabs of the last run and the
//! settings every tab's terminal UI is made with.

use super::selection::SelectionFile;
use super::Options;
use crate::router::{self, Arrangement, Tabs};
use crate::tab::Settings;
use crate::text;
use aura_ui::events::UiEvent;
use tokio::sync::mpsc;

/// The split of projects over tabs kept from the last run, if any.
fn saved_arrangement(options: &Options) -> Arrangement {
    options
        .tabs_file
        .as_deref()
        .map(router::load_arrangement)
        .unwrap_or_default()
}

/// The tabs as the last run left them, the split of projects over them
/// read back, and the file their selections are kept in.
pub(super) fn open_tabs(
    events: mpsc::Sender<UiEvent>,
    options: &Options,
    settings: Settings,
) -> (Tabs, Arrangement, SelectionFile) {
    let saved = saved_arrangement(options);
    let mut tabs = Tabs::new(events, settings, saved.clone());
    let selection = SelectionFile::open(options.selection_file.clone(), &mut tabs);
    (tabs, saved, selection)
}

/// What every tab's terminal UI is set up with.
pub(super) fn tab_settings(
    options: &Options,
    appearance: aura_ui_terminal::Appearance,
) -> Settings {
    Settings {
        verbose: options.verbose,
        appearance,
        alerts: aura_ui_terminal::AlertSettings::from_env(),
        measure: text::prose_cells,
    }
}
