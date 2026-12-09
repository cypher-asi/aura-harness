use super::*;
use crate::events::ChannelProjectEvent::ProbeCheckout as Probe;
use crate::host::PlacementView;

// Channel form

/// `app_with_channel` with the search row's "+" chosen.
fn app_with_channel_form() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_channel();
    open_new_channel_form(&mut app);
    (app, rx)
}

/// Click the search row's "+" on the CHANNELS list.
fn open_new_channel_form(app: &mut App) {
    app.set_new_channel_area(Rect::new(1, 20, 18, 1));
    app.click_channel_row(5, 20);
    assert_eq!(app.selected_channel(), app.channels().len());
    assert_eq!(app.state(), AppState::Form);
}

/// `app_with_channel_form` with projects `alpha` and `beta` listed.
fn app_with_channel_form_and_projects() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_channel();
    app.process_command(alpha_and_beta());
    open_new_channel_form(&mut app);
    (app, rx)
}

pub(super) fn form_focus(app: &App) -> Option<super::super::channel_form::ChannelField> {
    match app.form_focus()? {
        zui::kit::ModalFocus::Field(index) => app.channel_form()?.field_at(index),
        _ => None,
    }
}

pub(super) fn form_project(app: &App) -> Option<String> {
    app.channel_form()
        .and_then(super::super::channel_form::ChannelForm::project)
        .map(|project| project.id.clone())
}

/// From the form's first field, go on past the title and description to
/// the project.
fn focus_project(app: &mut App) {
    for _ in 0..3 {
        app.handle_key(key(KeyCode::Tab));
    }
    assert_eq!(
        form_focus(app),
        Some(super::super::channel_form::ChannelField::Project)
    );
}

pub(super) fn checkout_probe(rx: &mut mpsc::Receiver<UiEvent>) -> (u64, std::path::PathBuf) {
    match rx.try_recv().unwrap() {
        UiEvent::ChannelProject(Probe { generation, folder }) => (generation, folder),
        other => panic!("expected a checkout probe, got {other:?}"),
    }
}

fn no_checkout(app: &mut App, rx: &mut mpsc::Receiver<UiEvent>) {
    let (generation, folder) = checkout_probe(rx);
    app.process_command(UiCommand::Channel(
        crate::events::ChannelCommand::CheckoutProbed {
            generation,
            folder,
            root: None,
        },
    ));
}

#[test]
fn test_new_channel_row_opens_the_form() {
    let (mut app, mut rx) = app_with_channel_form();
    assert_eq!(app.state(), AppState::Form);
    assert_eq!(
        form_focus(&app),
        Some(super::super::channel_form::ChannelField::Slug)
    );
    let text = drawn_text(&mut app);
    for label in [
        "NEW CHANNEL",
        "Slug",
        "Title",
        "Description",
        "Folder",
        "‹ Choose a folder ›",
        "Repo",
        "Repo URL",
        "‹ In the cloud ›",
    ] {
        assert!(text.contains(label), "{label}:\n{text}");
    }
    assert!(!text.contains("Esc cancel"), "no key hints:\n{text}");
    assert!(rx.try_recv().is_err(), "opening sends nothing");
}

#[test]
fn test_the_form_offers_every_project_not_only_those_listed_here() {
    let (mut app, _rx) = app_with_channel();
    app.process_command(UiCommand::SetProjects(vec![project_summary("p1", "alpha")]));
    app.set_every_project(vec![
        project_summary("p1", "alpha"),
        project_summary("p2", "beta"),
    ]);
    open_new_channel_form(&mut app);
    focus_project(&mut app);
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Right));
    assert_eq!(form_project(&app).as_deref(), Some("p2"));
}

#[test]
fn a_browsed_subdirectory_is_probed_and_saved_with_its_deepest_project() {
    use crate::app::folder_picker::FolderPicker;
    use crate::events::ChannelCommand;

    let temp = tempfile::tempdir().unwrap();
    let outer = temp.path().canonicalize().unwrap();
    let inner = outer.join("repo");
    let picked = inner.join("src");
    std::fs::create_dir_all(&picked).unwrap();
    let (mut app, mut rx) = app_with_channel_form_and_projects();
    let mut projects = Vec::new();
    for (id, path) in [("outer", &outer), ("inner", &inner)] {
        let mut project = project_summary(id, id);
        project.folder = path.display().to_string();
        projects.push(project);
    }
    app.process_command(UiCommand::SetProjects(projects));
    type_keys(&mut app, "grid");
    focus_project(&mut app);
    app.handle_key(key(KeyCode::Enter));
    app.project_list.folder_picker = Some(FolderPicker::open(inner.clone()).unwrap());
    app.handle_key(key(KeyCode::End));
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    let (generation, folder) = checkout_probe(&mut rx);
    assert_eq!(folder, picked);
    assert_eq!(form_project(&app).as_deref(), Some("inner"));
    assert!(drawn_text(&mut app).contains(&picked.display().to_string()));
    app.process_command(UiCommand::Channel(ChannelCommand::CheckoutProbed {
        generation,
        folder,
        root: Some(inner),
    }));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::CreateChannel {
        project_id: Some(id), working_folder: Some(path), repo: crate::events::ChannelRepoSetup::Existing { url: None }, ..
    }) if id == "inner" && path == picked));
}

#[test]
fn test_an_invalid_slug_shows_the_hint_and_blocks_submit() {
    let (mut app, mut rx) = app_with_channel_form();
    type_keys(&mut app, "bad slug!");
    let text = drawn_text(&mut app);
    assert!(
        text.contains(super::super::channel_form::SLUG_HINT),
        "{text}"
    );

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert_eq!(app.state(), AppState::Form, "still open");
    assert!(rx.try_recv().is_err(), "nothing sent");

    // Enter on the last field submits, but not this slug either. Up from
    // the slug goes back past Confirm and Cancel.
    for _ in 0..3 {
        app.handle_key(key(KeyCode::Up));
    }
    assert_eq!(
        form_focus(&app),
        Some(super::super::channel_form::ChannelField::Placement)
    );
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::Form);
    assert_eq!(
        form_focus(&app),
        Some(super::super::channel_form::ChannelField::Slug),
        "the cursor goes back to the slug"
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn test_a_valid_form_submits_create_channel_and_closes() {
    let (mut app, mut rx) = app_with_channel_form_and_projects();
    type_keys(&mut app, "Zode-2");
    let text = drawn_text(&mut app);
    assert!(
        !text.contains(super::super::channel_form::SLUG_HINT),
        "uppercase is lowercased, so the slug is good:\n{text}"
    );
    app.handle_key(key(KeyCode::Tab));
    type_keys(&mut app, "Zode two");
    app.handle_key(key(KeyCode::Down));
    type_keys(&mut app, "Ship it");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        form_focus(&app),
        Some(super::super::channel_form::ChannelField::Project),
        "Enter on the description goes to the project"
    );
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(
        form_focus(&app),
        Some(super::super::channel_form::ChannelField::Repo),
        "Tab on the folder goes to the repo"
    );
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        form_focus(&app),
        Some(super::super::channel_form::ChannelField::Placement),
        "Enter on the repo skips its URL while there is none"
    );
    no_checkout(&mut app, &mut rx);
    assert!(rx.try_recv().is_err(), "not submitted yet");
    app.handle_key(key(KeyCode::Enter));

    assert_eq!(app.state(), AppState::Idle);
    assert!(app.channel_form().is_none());
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CreateChannel {
            slug,
            title,
            description,
            project_id: Some(project),
            placement: PlacementView::Cloud,
            repo: crate::events::ChannelRepoSetup::None,
            ..
        }) if slug == "zode-2" && title == "Zode two" && description == "Ship it"
            && project == "p1"
    ));
    assert!(rx.try_recv().is_err(), "exactly one event");
}

#[test]
fn test_a_new_channel_needs_a_folder_and_says_so_once_refused() {
    use super::super::channel_form::{ChannelField, FOLDER_HINT, FOLDER_REQUIRED};
    let (mut app, mut rx) = app_with_channel_form_and_projects();
    type_keys(&mut app, "grid");
    let text = drawn_text(&mut app);
    assert!(text.contains(FOLDER_HINT), "{text}");
    assert!(!text.contains(FOLDER_REQUIRED), "not red on open:\n{text}");

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert_eq!(app.state(), AppState::Form, "still open");
    assert_eq!(form_focus(&app), Some(ChannelField::Project));
    assert!(rx.try_recv().is_err(), "nothing sent");
    let text = drawn_text(&mut app);
    assert!(text.contains(FOLDER_REQUIRED), "{text}");

    app.handle_key(key(KeyCode::Right));
    no_checkout(&mut app, &mut rx);
    let text = drawn_text(&mut app);
    assert!(!text.contains(FOLDER_REQUIRED), "{text}");
    assert!(text.contains("on a cloud machine of its own"), "{text}");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CreateChannel {
            project_id: Some(project),
            placement: PlacementView::Cloud,
            ..
        }) if project == "p1"
    ));
}

#[test]
fn test_tab_in_the_form_walks_every_field_and_the_buttons_and_wraps() {
    use super::super::channel_form::ChannelField;
    use zui::kit::ModalFocus;
    let (mut app, _rx) = app_with_channel_form();
    let mut forward = Vec::new();
    // The repo URL is skipped while no repo is chosen.
    for _ in 0..ChannelField::CREATE.len() + 1 {
        app.handle_key(key(KeyCode::Tab));
        forward.extend(app.form_focus());
    }
    let form = app.channel_form().unwrap();
    let field = |field: ChannelField| ModalFocus::Field(form.row_of(field));
    assert_eq!(
        forward,
        [
            field(ChannelField::Title),
            field(ChannelField::Description),
            field(ChannelField::Project),
            field(ChannelField::Repo),
            field(ChannelField::Placement),
            ModalFocus::Cancel,
            ModalFocus::Confirm,
            field(ChannelField::Slug),
        ]
    );
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.form_focus(), Some(ModalFocus::Confirm), "Up wraps");
}

#[test]
fn test_left_and_right_on_the_project_cycle_none_each_project_and_new() {
    let (mut app, _rx) = app_with_channel_form_and_projects();
    focus_project(&mut app);
    assert_eq!(form_project(&app), None);
    assert!(!new_project(&app));
    let mut forward = Vec::new();
    for _ in 0..2 {
        app.handle_key(key(KeyCode::Right));
        forward.push(form_project(&app));
    }
    assert_eq!(forward, [Some("p1".to_string()), Some("p2".to_string())]);
    app.handle_key(key(KeyCode::Right));
    assert!(new_project(&app), "after the projects comes New project");
    let text = drawn_text(&mut app);
    assert!(text.contains("‹ New project ›"), "{text}");
    assert!(
        text.contains(super::super::channel_form::NEW_PROJECT_HINT),
        "{text}"
    );
    app.handle_key(key(KeyCode::Right));
    assert_eq!(form_project(&app), None);
    assert!(!new_project(&app), "Right wraps to None");
    app.handle_key(key(KeyCode::Left));
    assert!(new_project(&app), "Left from None is New project");
}

pub(super) fn new_project(app: &App) -> bool {
    app.channel_form()
        .is_some_and(super::super::channel_form::ChannelForm::is_new_project)
}

#[test]
fn test_new_project_picks_a_folder_and_the_form_selects_it() {
    let (mut app, mut rx) = app_with_channel_form_and_projects();
    type_keys(&mut app, "grid");
    focus_project(&mut app);
    app.handle_key(key(KeyCode::Left));
    assert!(new_project(&app));

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert_eq!(app.state(), AppState::Form, "no project yet");
    assert!(rx.try_recv().is_err());

    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::SelectingFolder);
    assert!(
        app.channel_form().is_some(),
        "the form stays under the browser"
    );
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.state(), AppState::Form);
    assert!(new_project(&app));
    assert!(app.folder_picker().is_none());
    assert!(rx.try_recv().is_err(), "Esc picks nothing");

    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::SelectingFolder);
    // The first row is "Use this folder", the directory the browser opened.
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::Form, "the form is back");
    assert!(new_project(&app), "until the project is listed");
    let folder = match rx.try_recv() {
        Ok(UiEvent::CreateProject {
            folder,
            switch: false,
        }) => folder,
        other => panic!("expected a project that stays put, got {other:?}"),
    };
    no_checkout(&mut app, &mut rx);
    assert!(rx.try_recv().is_err());

    app.process_command(UiCommand::SetProjects(vec![
        project_summary("p1", "alpha"),
        crate::events::ProjectSummary {
            id: "p9".to_string(),
            name: "here".to_string(),
            folder: folder.display().to_string(),
            ..crate::events::ProjectSummary::default()
        },
    ]));
    assert_eq!(form_project(&app), Some("p9".to_string()));
    assert!(!new_project(&app));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CreateChannel { slug, project_id: Some(project), .. })
            if slug == "grid" && project == "p9"
    ));
}

#[test]
fn test_enter_on_agents_run_submits_the_chosen_project() {
    let (mut app, mut rx) = app_with_channel_form_and_projects();
    type_keys(&mut app, "zode-2");
    focus_project(&mut app);
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Right));
    no_checkout(&mut app, &mut rx);
    no_checkout(&mut app, &mut rx);
    for code in [KeyCode::Tab, KeyCode::Enter] {
        app.handle_key(key(code));
        assert_eq!(app.state(), AppState::Form, "advance to placement");
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.state(), AppState::Idle);
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CreateChannel { slug, title, project_id: Some(project), .. })
            if slug == "zode-2" && title == "zode-2" && project == "p2"
    ));
    assert!(rx.try_recv().is_err());
}

#[test]
fn test_a_new_channel_starts_without_a_folder_whatever_agent_was_on_screen() {
    let in_project = |id: &str, project: &str| crate::events::AgentSummary {
        project_id: Some(project.to_string()),
        ..agent(id, id)
    };
    let (mut app, _rx) = app_with_agents();
    app.process_command(alpha_and_beta());
    app.process_command(UiCommand::SetAgents(vec![
        in_project("aa", "p1"),
        in_project("bb", "p2"),
    ]));
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    app.process_command(UiCommand::SetChannels(vec![zode("aa")]));
    app.show_agents_tab(AgentsTab::Channels);
    open_new_channel_form(&mut app);
    assert_eq!(form_project(&app), None);
    let text = drawn_text(&mut app);
    assert!(text.contains("‹ Choose a folder ›"), "{text}");
    assert!(!text.contains("‹ beta ›"), "{text}");
}

#[test]
fn test_a_chosen_project_that_leaves_the_projects_list_falls_back_to_none() {
    let (mut app, _rx) = app_with_channel_form_and_projects();
    focus_project(&mut app);
    app.handle_key(key(KeyCode::Right));
    assert_eq!(form_project(&app), Some("p1".to_string()));
    app.process_command(UiCommand::SetProjects(vec![
        project_summary("p1", "alpha"),
        project_summary("p3", "gamma"),
    ]));
    assert_eq!(form_project(&app), Some("p1".to_string()), "still listed");
    app.process_command(UiCommand::SetProjects(vec![project_summary("p2", "beta")]));
    assert_eq!(form_project(&app), None);
    assert_eq!(app.state(), AppState::Form, "the form stays open");
}

#[test]
fn test_esc_cancels_the_form_without_an_event() {
    let (mut app, mut rx) = app_with_channel_form();
    type_keys(&mut app, "zode");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.state(), AppState::Idle);
    assert!(app.channel_form().is_none());
    assert!(rx.try_recv().is_err());
}

#[test]
fn test_kernel_panel_commands_leave_the_layout_alone_while_a_channel_is_open() {
    let (_dir, mut app) = app_in_channel("co");
    let before = (
        app.panels.record_visible,
        app.panels.side_expanded,
        app.panels.sandbox_visible,
    );
    app.show_members();
    app.show_policies();
    app.show_inbox();
    assert_eq!(
        (
            app.panels.record_visible,
            app.panels.side_expanded,
            app.panels.sandbox_visible,
        ),
        before
    );
    assert!(
        !app.record_panel_visible(),
        "the channel still fills the column"
    );
}

#[test]
fn test_a_kernel_record_jump_in_a_channel_only_says_the_panel_is_away() {
    let (_dir, mut app) = app_in_channel("co");
    app.process_command(UiCommand::SetRecords(vec![
        crate::app::detail_tests::record(1),
    ]));
    app.show_turn_records(0);
    assert!(app
        .notification()
        .is_some_and(|(text, _)| text.contains("PROJECTS")));
}
