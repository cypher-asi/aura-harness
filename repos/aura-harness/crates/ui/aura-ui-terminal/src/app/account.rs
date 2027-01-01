//! The signed-in user, their plans and the models they can pick from.

use super::model_picker::{ModelPicker, PickerLayout};
use crate::events::{LinkedPlanView, ModelOptionView, PlanView, ZidAccountView};

/// The signed-in user, plans and models.
#[derive(Debug, Default)]
pub(crate) struct Account {
    /// Whether the local API server is up, as it last reported; `None`
    /// until its first report, so a slow start is no outage
    pub(crate) api_active: Option<bool>,
    /// The Postgres sync's line while its database is offline
    pub(crate) db_sync: Option<String>,
    /// Whether the phone link shares this app with the user's phone, as
    /// the session last said; `None` where there is no phone link (a
    /// hub driven from elsewhere), which hides its setting
    pub(crate) phone_link: Option<bool>,
    /// Stored email during login flow (between email and password steps)
    pub(crate) login_email: String,
    /// Models offered by the selector
    pub(crate) models: Vec<ModelOptionView>,
    /// Id of the selected model (`gate` when Gate picks it)
    pub(crate) current_model: String,
    /// The model and route Gate sends the next turn to
    pub(crate) model_route: Option<String>,
    /// Thinking level pinned for every turn; `None` when each model picks
    pub(crate) thinking: Option<String>,
    /// Logged-in user's display name (`None` = guest)
    pub(crate) user: Option<String>,
    /// The ZID account's email, identity id and sign-in time; `None` when
    /// signed out or when the sign-in has no session behind it
    pub(crate) zid: Option<ZidAccountView>,
    /// Labels of the usable linked plans
    pub(crate) plans: Vec<String>,
    /// Every linked plan with its details, usable or not, in link order
    pub(crate) linked: Vec<LinkedPlanView>,
    pub(crate) usage: Vec<crate::events::PlanUsageView>,
    pub(crate) checks: std::collections::HashMap<String, super::subscription::Check>,
    pub(crate) refresh_rows: Vec<(ratatui::layout::Rect, String)>,
    /// Stable link id awaiting confirmation on the current account page.
    pub(crate) pending_unlink: Option<String>,
    /// The active agent's current plan
    pub(crate) active_plan: Option<PlanView>,
    /// Model selector state: tab, filter and highlighted row
    pub(crate) model_picker: ModelPicker,
    /// Where the model selector's rows were drawn, for clicks
    pub(crate) model_picker_layout: PickerLayout,
}
