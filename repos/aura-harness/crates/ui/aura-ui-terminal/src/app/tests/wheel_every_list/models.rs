//! The model picker, filled with more models than it shows.

use super::*;

/// Offer more models than the picker shows, and open it.
pub(super) fn fill_models(app: &mut App) {
    let options = (0..ROWS)
        .map(|n| crate::events::ModelOptionView {
            id: format!("local/m{n:02}"),
            label: format!("Model {n:02}"),
            local: true,
            installed: true,
            group: "Local".to_string(),
            provider: None,
            available: true,
            context_window: None,
        })
        .collect();
    app.process_command(UiCommand::SetModels {
        options,
        current: "local/m00".to_string(),
        route: None,
        user: None,
        account: None,
        linked: Vec::new(),
        plans: Vec::new(),
        thinking: None,
    });
    app.handle_command("/model");
}
