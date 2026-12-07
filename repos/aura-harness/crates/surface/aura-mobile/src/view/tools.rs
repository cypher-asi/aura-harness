use super::*;
use crate::Screen;

impl View {
    pub(super) fn history(&mut self, app: &App, r: Rect) {
        self.label(
            "Prompt history",
            Rect::new(r.x + 16., 16., r.w - 105., 40.),
            24.,
            true,
        );
        self.button(
            Rect::new(r.x + r.w - 80., 10., 68., 44.),
            "Back",
            Tap::Screen(Screen::Chat),
        );
        let rows = app
            .account
            .agents
            .get(&app.agent)
            .into_iter()
            .flat_map(|c| c.messages.iter().rev())
            .filter(|m| m.author == "You")
            .map(|m| (m.text.clone(), Tap::Insert(m.text.clone())))
            .collect::<Vec<_>>();
        if rows.is_empty() {
            self.label(
                "No previous prompts",
                Rect::new(r.x + 16., 78., r.w - 32., 42.),
                16.,
                false,
            );
        }
        self.action_rows(app, r, rows);
    }
    pub(super) fn message_tools(&mut self, app: &App, r: Rect) {
        self.label(
            "Message tools",
            Rect::new(r.x + 16., 16., r.w - 105., 40.),
            24.,
            true,
        );
        self.button(
            Rect::new(r.x + r.w - 80., 10., 68., 44.),
            "Done",
            Tap::Screen(Screen::Chat),
        );
        let rows = tool_rows(app);
        self.action_rows(app, r, rows);
    }
    #[allow(clippy::too_many_lines)] // The account supplies the two selectable option lists.
    pub(super) fn session_options(&mut self, app: &App, r: Rect) {
        let models = app.screen == Screen::Models;
        let Some(chat) = app.account.agents.get(&app.agent) else {
            return;
        };
        let title = if models {
            "Choose model"
        } else {
            "Thinking level"
        };
        self.label(title, Rect::new(r.x + 16., 16., r.w - 105., 40.), 24., true);
        self.button(
            Rect::new(r.x + r.w - 80., 10., 68., 44.),
            "Back",
            Tap::Screen(Screen::Chat),
        );
        let rows: Vec<_> = if models {
            chat.model_options
                .iter()
                .filter(|m| m.available)
                .map(|m| {
                    let title = if m.id == chat.selected_model {
                        format!("✓ {}", m.label)
                    } else {
                        m.label.clone()
                    };
                    (
                        title,
                        Tap::Configure(aura_client::composer::Preference::Model(m.id.clone())),
                    )
                })
                .collect()
        } else {
            aura_client::composer::THINKING_LEVELS
                .iter()
                .map(|&level| {
                    let title = if level == chat.thinking_level.as_deref().unwrap_or("auto") {
                        format!("✓ {level}")
                    } else {
                        level.into()
                    };
                    (
                        title,
                        Tap::Configure(aura_client::composer::Preference::Thinking(level.into())),
                    )
                })
                .collect()
        };
        if rows.is_empty() {
            self.label(
                "No models available",
                Rect::new(r.x + 16., 78., r.w - 32., 42.),
                16.,
                false,
            );
        }
        self.action_rows(app, r, rows);
    }
    fn action_rows(&mut self, app: &App, r: Rect, rows: Vec<(String, Tap)>) {
        let top = 74.;
        let bottom = r.h - if app.notice.is_empty() { 12. } else { 50. };
        self.scroll_sign = -1.;
        self.scroll_limit = (rows.len() as f32 * 50. - (bottom - top)).max(0.);
        for (i, (title, action)) in rows.into_iter().enumerate() {
            let y = top + i as f32 * 50. - app.scroll.min(self.scroll_limit);
            if y < top || y + 44. > bottom {
                continue;
            }
            self.button(Rect::new(r.x + 14., y, r.w - 28., 44.), &title, action);
        }
    }
}

impl View {
    #[allow(clippy::too_many_lines)] // Actions depend on the revision the user is reading and editing.
    pub(super) fn review_plan(&mut self, app: &App, r: Rect) {
        let Some((plan, body)) = &app.plan_edit else {
            return;
        };
        self.label(
            &plan.name,
            Rect::new(r.x + 12., 16., r.w - 102., 45.),
            19.,
            true,
        );
        self.button(
            Rect::new(r.x + r.w - 82., 10., 70., 44.),
            "Back",
            Tap::Screen(Screen::Chat),
        );
        self.field(
            app,
            Field::PlanText,
            Rect::new(r.x + 12., 70., r.w - 24., (r.h - 148.).max(48.)),
            "Plan text",
        );
        let current = app
            .account
            .reviews
            .get(&app.channel)
            .into_iter()
            .flatten()
            .any(|p| {
                p.member == plan.member
                    && p.text == plan.text
                    && p.at_ms == plan.at_ms
                    && !p.revising
            });
        if current {
            self.button(
                Rect::new(r.x + 12., r.h - 62., 104., 46.),
                "Decline plan",
                Tap::DecidePlan(false),
            );
            if !body.trim().is_empty() {
                self.button(
                    Rect::new(r.x + r.w - 128., r.h - 62., 116., 46.),
                    "Build plan",
                    Tap::DecidePlan(true),
                );
            }
        } else {
            self.label(
                "This plan has changed. Reopen it from chat.",
                Rect::new(r.x + 12., r.h - 62., r.w - 24., 54.),
                15.,
                false,
            );
        }
    }
    pub(super) fn queue_editor(&mut self, app: &App, r: Rect) {
        self.label(
            "Edit queued message",
            Rect::new(r.x + 16., 14., r.w - 32., 42.),
            21.,
            true,
        );
        self.field(
            app,
            Field::QueueEdit,
            Rect::new(r.x + 16., 72., r.w - 32., (r.h - 170.).clamp(50., 200.)),
            "Queued message",
        );
        self.button(
            Rect::new(r.x + 16., r.h - 64., 80., 48.),
            "Back",
            Tap::Screen(Screen::Tools),
        );
        self.button(
            Rect::new(r.x + r.w - 132., r.h - 64., 116., 48.),
            "Save change",
            Tap::Queue(
                app.queue_edit.0,
                aura_client::QueueChange::Edit {
                    text: app.queue_edit.1.clone(),
                },
            ),
        );
    }
}

#[allow(clippy::too_many_lines)] // The rows follow their display order in the composer menu.
fn tool_rows(app: &App) -> Vec<(String, Tap)> {
    let mut rows = vec![
        ("Add photo or file".to_owned(), Tap::Attach),
        ("Save draft".into(), Tap::Save),
        ("Prompt history".into(), Tap::Screen(Screen::History)),
        ("Choose model".into(), Tap::Screen(Screen::Models)),
        ("Thinking level".into(), Tap::Screen(Screen::Thinking)),
    ];
    if app
        .account
        .channels
        .iter()
        .any(|c| c.id == app.channel && c.coordinator_id == app.agent)
    {
        rows.extend(
            app.account
                .reviews
                .get(&app.channel)
                .into_iter()
                .flatten()
                .map(|p| {
                    (
                        format!("Review plan · {}", p.name),
                        Tap::ReadPlan(p.member.clone()),
                    )
                }),
        );
    }
    {
        let files = app.files();
        rows.extend(
            files
                .iter()
                .enumerate()
                .map(|(i, f)| (format!("Remove {}", f.name), Tap::RemoveUpload(i))),
        );
    }
    rows.extend(
        aura_client::composer::COMMANDS
            .iter()
            .map(|c| (c.to_string(), Tap::Insert(format!("{c} ")))),
    );
    if let Some(chat) = app.account.agents.get(&app.agent) {
        for (i, item) in chat.queue.iter().enumerate() {
            use aura_client::QueueChange;
            if item.editable {
                rows.push((
                    format!("Edit · {}", item.text),
                    Tap::EditQueued(item.id, item.text.clone()),
                ));
            }
            rows.push((
                format!("Send now · {}", item.text),
                Tap::Queue(item.id, QueueChange::Send),
            ));
            if i > 0 {
                rows.push((
                    format!("Move up · {}", item.text),
                    Tap::Queue(item.id, QueueChange::Move { index: i - 1 }),
                ));
            }
            rows.push((
                format!("Remove from queue · {}", item.text),
                Tap::Queue(item.id, QueueChange::Remove),
            ));
        }
    }
    rows
}
