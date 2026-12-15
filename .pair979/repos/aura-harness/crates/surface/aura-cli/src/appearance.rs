//! The user's appearance (day or night, panel borders) for the terminal
//! UI, read from its file on the blocking pool before the screen opens
//! (see [`aura_ui_terminal::AppearanceFile`]).

use aura_app::session::{self, SessionOptions};
use aura_ui_terminal::themes::ThemeChoice;
use aura_ui_terminal::{App, Appearance, AppearanceFile, Terminal};

/// The terminal, drawn as the user last chose or as `request`
/// (`--theme`) asks for this run, keeping the user's changes in their
/// appearance file; `app` shows the same appearance.
///
/// # Errors
///
/// Fails when the terminal can't be set up.
pub(crate) async fn terminal(
    options: &SessionOptions,
    request: Option<&str>,
    app: &mut App,
) -> std::io::Result<Terminal> {
    let path = session::appearance_file(options);
    let read = path.clone();
    let saved = tokio::task::spawn_blocking(move || Appearance::load(&read))
        .await
        .unwrap_or_default();
    let choice = ThemeChoice::new(saved, request);
    app.restore_appearance(choice.appearance());
    let file = AppearanceFile::with_saved(Some(path), saved);
    Ok(Terminal::new(choice.theme())?.with_appearance(file, choice))
}
