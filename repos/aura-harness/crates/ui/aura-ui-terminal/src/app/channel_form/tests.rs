use super::*;
use crate::app::form_modal::{CreateForm, FormKind, FormOutcome, OpenForm};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zui_kit::ModalFocus;

pub(super) fn project(id: &str, name: &str) -> ProjectSummary {
    ProjectSummary {
        id: id.into(),
        name: name.into(),
        folder: format!("/src/{name}"),
        ..ProjectSummary::default()
    }
}

fn view(id: &str, name: &str) -> ChannelProjectView {
    ChannelProjectView {
        id: id.into(),
        name: name.into(),
        folder: format!("/src/{name}"),
        github: None,
    }
}

pub(super) fn chosen(form: &ChannelForm) -> Option<&str> {
    form.project().map(|project| project.id.as_str())
}

#[test]
fn slugs_are_lowercase_letters_digits_and_dashes_up_to_40() {
    for (slug, valid) in [
        ("release", true),
        ("v2-launch", true),
        ("-", true),
        (&"a".repeat(MAX_SLUG), true),
        ("", false),
        (&"a".repeat(MAX_SLUG + 1), false),
        ("Release", false),
        ("two words", false),
        ("under_score", false),
        ("café", false),
    ] {
        assert_eq!(is_valid_slug(slug), valid, "{slug:?}");
    }
}

/// `form` open in the dialog host, as the app opens it.
pub(super) fn open(form: ChannelForm) -> OpenForm {
    OpenForm::new(FormKind::Channel(Box::new(form)))
}

/// The channel form the host holds.
pub(super) fn form(open: &OpenForm) -> &ChannelForm {
    match &open.kind {
        FormKind::Channel(form) => form,
        _ => unreachable!("a channel form"),
    }
}

/// The field with the keys, `None` on a button.
pub(super) fn focus(open: &OpenForm) -> Option<ChannelField> {
    open.focused_field()
        .and_then(|row| form(open).field_at(row))
}

/// Give the keys to `field`.
pub(super) fn go(open: &mut OpenForm, field: ChannelField) {
    let row = form(open).row_of(field);
    open.focus(row);
}

/// A new channel's form with project `p1` (`alpha`) chosen as its folder.
pub(super) fn with_folder() -> ChannelForm {
    let mut form = ChannelForm::create(&[project("p1", "alpha")]);
    form.cycle_project(true);
    form
}

/// Press `code`, and say whether the dialog sent nothing.
pub(super) fn press(open: &mut OpenForm, code: KeyCode) -> bool {
    matches!(open.key(KeyEvent::from(code)), FormOutcome::Stay)
}

/// What the dialog sends on Ctrl+Enter, or the field it puts the keys on.
pub(super) fn submit(open: &mut OpenForm) -> Result<UiEvent, Option<ChannelField>> {
    match open.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)) {
        FormOutcome::Send(event) => Ok(event),
        _ => Err(focus(open)),
    }
}

#[test]
fn typed_uppercase_is_lowercased_in_the_slug_only() {
    let mut open = open(ChannelForm::default());
    open.paste("Zode");
    go(&mut open, ChannelField::Title);
    open.paste("Zode\nrelease");
    assert_eq!(form(&open).text(ChannelField::Slug), "zode");
    assert_eq!(form(&open).text(ChannelField::Title), "Zoderelease");
    go(&mut open, ChannelField::Slug);
    press(&mut open, KeyCode::Char('X'));
    assert_eq!(form(&open).text(ChannelField::Slug), "zodex", "typed too");
}

#[test]
fn an_empty_title_becomes_the_slug() {
    let mut open = open(with_folder());
    open.paste("zode");
    go(&mut open, ChannelField::Title);
    open.paste("   ");
    assert!(matches!(
        submit(&mut open),
        Ok(UiEvent::CreateChannel {
            slug,
            title,
            description,
            project_id: Some(project),
            placement: PlacementView::Cloud,
            target_branch: None,
            repo: crate::events::ChannelRepoSetup::None,
        }) if slug == "zode" && title == "zode" && description.is_empty() && project == "p1"
    ));
}

#[test]
fn tab_walks_the_fields_then_the_buttons_and_wraps() {
    let create = ChannelForm::default();
    for field in ChannelField::CREATE {
        assert_eq!(create.field_at(create.row_of(field)), Some(field));
    }
    let mut open = open(create);
    let mut order = Vec::new();
    // The repo URL is skipped while no repo is chosen.
    for _ in 0..ChannelField::CREATE.len() + 1 {
        press(&mut open, KeyCode::Tab);
        order.push(open.modal.focus);
    }
    let field = |field: ChannelField| ModalFocus::Field(form(&open).row_of(field));
    assert_eq!(
        order,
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
    press(&mut open, KeyCode::BackTab);
    assert_eq!(open.modal.focus, ModalFocus::Confirm);
}

#[test]
fn where_agents_run_starts_in_the_cloud_and_flips_both_ways() {
    let mut open = open(ChannelForm::create(&[project("p1", "alpha")]));
    open.paste("zode");
    go(&mut open, ChannelField::Placement);
    assert_eq!(form(&open).placement(), PlacementView::Cloud);
    for (code, placement) in [
        (KeyCode::Right, PlacementView::Local),
        (KeyCode::Left, PlacementView::Cloud),
        (KeyCode::Char(' '), PlacementView::Local),
    ] {
        assert!(press(&mut open, code));
        assert_eq!(form(&open).placement(), placement, "{code:?}");
    }
    press(&mut open, KeyCode::Char('a'));
    open.paste("pasted");
    assert!(form(&open)
        .fields
        .iter()
        .all(|field| field.text != "pasted"));

    assert_eq!(submit(&mut open).err(), Some(Some(ChannelField::Project)));
    press(&mut open, KeyCode::Right);
    assert!(matches!(
        submit(&mut open),
        Ok(UiEvent::CreateChannel {
            project_id: Some(project),
            placement: PlacementView::Local,
            ..
        }) if project == "p1"
    ));
}

#[test]
fn a_refused_slug_is_said_under_it_once_typed() {
    let mut form = ChannelForm::default();
    assert_eq!(form.fields()[0].error, None, "empty is not refused yet");
    form.fields[0] = FieldText::at_end("two words");
    assert_eq!(form.fields()[0].error.as_deref(), Some(SLUG_HINT));
}

#[test]
fn left_and_right_cycle_none_every_project_and_new_project() {
    let projects = [project("p1", "alpha"), project("p2", "beta")];
    let mut open = open(ChannelForm::create(&projects));
    open.paste("zode");
    go(&mut open, ChannelField::Project);
    let mut forward = Vec::new();
    for _ in 0..4 {
        assert!(press(&mut open, KeyCode::Right));
        forward.push(chosen(form(&open)).map(str::to_string));
    }
    assert_eq!(
        forward,
        [Some("p1".to_string()), Some("p2".to_string()), None, None]
    );
    assert!(!form(&open).is_new_project(), "the last step wraps to None");
    press(&mut open, KeyCode::Left);
    assert!(
        form(&open).is_new_project(),
        "None's previous choice is New project"
    );
    assert_eq!(submit(&mut open).err(), Some(Some(ChannelField::Project)));
    press(&mut open, KeyCode::Left);
    assert_eq!(chosen(form(&open)), Some("p2"));
    press(&mut open, KeyCode::Char(' '));
    assert!(form(&open).is_new_project(), "Space goes on to New project");
    assert!(matches!(
        open.key(KeyEvent::from(KeyCode::Enter)),
        FormOutcome::Run(crate::app::form_modal::FormAction::BrowseFolder)
    ));
}

#[test]
fn typing_on_the_project_is_ignored() {
    let mut open = open(ChannelForm::create(&[project("p1", "alpha")]));
    go(&mut open, ChannelField::Project);
    press(&mut open, KeyCode::Char('a'));
    open.paste("pasted");
    assert_eq!(chosen(form(&open)), None);
    assert!(form(&open).fields.iter().all(|field| field.text.is_empty()));
}

#[test]
fn a_chosen_project_that_drops_out_of_the_list_falls_back_to_none() {
    let mut form = ChannelForm::create(&[project("p1", "alpha"), project("p2", "beta")]);
    form.cycle_project(true);
    form.cycle_project(true);
    assert_eq!(chosen(&form), Some("p2"));
    form.set_projects(&[project("p2", "beta"), project("p3", "gamma")]);
    assert_eq!(chosen(&form), Some("p2"), "still listed");
    form.set_projects(&[project("p1", "alpha")]);
    assert_eq!(chosen(&form), None);
}

#[test]
fn editing_keeps_the_channels_own_project_and_skips_the_slug() {
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        title: "Zode".into(),
        project: Some(view("p9", "own")),
        ..ChannelSummary::default()
    };
    let mut edit = ChannelForm::edit(&channel, &[project("p1", "alpha")]);
    assert_eq!(chosen(&edit), Some("p9"), "kept though not listed");
    edit.set_projects(&[]);
    assert_eq!(chosen(&edit), Some("p9"));
    let mut open = open(edit);
    assert_eq!(
        focus(&open),
        Some(ChannelField::Title),
        "it starts on the title"
    );
    open.modal.focus(ModalFocus::Confirm);
    press(&mut open, KeyCode::Tab);
    assert_eq!(
        focus(&open),
        Some(ChannelField::Title),
        "Tab skips the slug"
    );
    open.paste("x");
    go(&mut open, ChannelField::Slug);
    open.paste("renamed");
    assert_eq!(
        form(&open).text(ChannelField::Slug),
        "zode",
        "the slug stays"
    );
}

#[test]
fn editing_starts_on_where_the_channels_agents_run_and_sends_it_back() {
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        title: "Zode".into(),
        project: Some(view("p9", "own")),
        placement: PlacementView::Cloud,
        ..ChannelSummary::default()
    };
    let mut open = open(ChannelForm::edit(&channel, &[]));
    assert_eq!(form(&open).placement(), PlacementView::Cloud);
    assert!(matches!(
        form(&open).submission(),
        Ok(UiEvent::UpdateChannel {
            placement: PlacementView::Cloud,
            ..
        })
    ));

    // Clearing the project of a cloud channel is refused until it runs
    // its agents locally. "None" is the choice before the channel's
    // project; the one after is "New project".
    go(&mut open, ChannelField::Project);
    press(&mut open, KeyCode::Left);
    assert_eq!(chosen(form(&open)), None);
    assert!(!form(&open).is_new_project());
    assert_eq!(submit(&mut open).err(), Some(Some(ChannelField::Project)));
    go(&mut open, ChannelField::Placement);
    press(&mut open, KeyCode::Left);
    assert!(matches!(
        submit(&mut open),
        Ok(UiEvent::UpdateChannel {
            project_id: None,
            placement: PlacementView::Local,
            ..
        })
    ));
}

#[test]
fn a_picked_folder_becomes_the_chosen_project_once_it_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let mut form = ChannelForm::create(&[]);
    form.fields[0] = FieldText::at_end("zode");
    form.cycle_project(false);
    assert!(form.is_new_project());
    form.await_created_folder(dir.path().to_path_buf());
    assert_eq!(form.submission().err(), Some(ChannelField::Project));
    form.set_projects(&[ProjectSummary {
        id: "p9".into(),
        name: "site".into(),
        folder: folder.display().to_string(),
        ..ProjectSummary::default()
    }]);
    assert_eq!(chosen(&form), Some("p9"));
    assert!(form.pending_folder().is_none());
    assert!(matches!(
        form.submission(),
        Ok(UiEvent::CreateChannel { project_id: Some(project), .. }) if project == "p9"
    ));
}

#[test]
fn a_picked_folder_selects_the_project_the_session_opened_for_it() {
    let listed = [project("p1", "alpha"), project("p2", "beta")];
    let mut form = ChannelForm::create(&listed);
    form.cycle_project(false);
    let picked = std::path::PathBuf::from("/src/beta/repos/inner");
    form.await_created_folder(picked.clone());

    // Another folder's answer is not this form's.
    form.project_opened(std::path::Path::new("/src/alpha"), "p1".into());
    assert!(form.is_new_project());
    // A project listed already, whose folder holds the one picked.
    form.project_opened(&picked, "p2".into());
    assert_eq!(chosen(&form), Some("p2"));
    assert!(form.pending_folder().is_none());
}

#[test]
fn a_named_project_is_selected_when_it_is_listed_after_the_answer() {
    let mut form = ChannelForm::create(&[project("p1", "alpha")]);
    form.cycle_project(false);
    let picked = std::path::PathBuf::from("/src/gamma");
    form.await_created_folder(picked.clone());
    form.project_opened(&picked, "p9".into());
    assert!(form.is_new_project(), "not listed yet");
    form.set_projects(&[project("p1", "alpha"), project("p9", "gamma")]);
    assert_eq!(chosen(&form), Some("p9"));
}

#[test]
fn leaving_new_project_forgets_the_folder_it_was_waiting_on() {
    let mut form = ChannelForm::create(&[project("p1", "alpha")]);
    form.cycle_project(false);
    form.await_created_folder(std::path::PathBuf::from("/src/gamma"));
    form.cycle_project(true);
    assert!(!form.is_new_project());
    form.set_projects(&[project("p1", "alpha"), project("p9", "gamma")]);
    assert_eq!(chosen(&form), None, "the folder was forgotten");
}

#[test]
fn an_empty_title_in_an_edit_keeps_the_old_one() {
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        title: "Zode release".into(),
        ..ChannelSummary::default()
    };
    let mut form = ChannelForm::edit(&channel, &[]);
    form.fields[1] = FieldText::default();
    assert!(matches!(
        form.submission(),
        Ok(UiEvent::UpdateChannel { channel_id, title, project_id: None, .. })
            if channel_id == "c1" && title == "Zode release"
    ));
}

#[test]
fn ctrl_a_selects_the_focused_field_and_a_paste_replaces_it() {
    let mut open = open(ChannelForm::default());
    open.paste("zode");
    open.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    assert_eq!(form(&open).selection(ChannelField::Slug), Some(0..4));
    open.paste("release");
    assert_eq!(form(&open).text(ChannelField::Slug), "release");
    assert_eq!(form(&open).selection(ChannelField::Slug), None);
}

#[test]
fn only_the_edit_form_has_the_target_branch_last_sent_trimmed() {
    let create = with_folder();
    assert_eq!(create.fields().len(), ChannelField::CREATE.len());
    assert!(!format!("{:?}", create.fields()).contains("Target branch"));
    let mut open_create = open(create);
    open_create.paste("grid");
    assert!(matches!(
        submit(&mut open_create),
        Ok(UiEvent::CreateChannel {
            target_branch: None,
            ..
        })
    ));

    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "grid".into(),
        target_branch: Some("release".into()),
        target: Some(crate::events::TargetBranchView {
            branch: "release".into(),
            source: crate::events::TargetBranchSource::Setting,
            ..Default::default()
        }),
        ..ChannelSummary::default()
    };
    let mut open = open_edit(&channel);
    assert_eq!(form(&open).fields().len(), ChannelField::EDIT.len());
    assert_eq!(form(&open).text(ChannelField::TargetBranch), "release");
    go(&mut open, ChannelField::Placement);
    press(&mut open, KeyCode::Tab);
    assert_eq!(
        focus(&open),
        Some(ChannelField::TargetBranch),
        "the last field"
    );
    open.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    open.paste(" develop ");
    assert!(matches!(
        form(&open).submission(),
        Ok(UiEvent::UpdateChannel { target_branch: Some(branch), .. }) if branch == "develop"
    ));
    open.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    open.paste("  ");
    assert!(matches!(
        submit(&mut open),
        Ok(UiEvent::UpdateChannel { channel_id, target_branch: None, .. }) if channel_id == "c1"
    ));
}

#[test]
fn an_empty_target_branch_shows_what_it_detects() {
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "grid".into(),
        target: Some(crate::events::TargetBranchView {
            branch: "master".into(),
            source: crate::events::TargetBranchSource::RemoteDefault,
            ..Default::default()
        }),
        ..ChannelSummary::default()
    };
    let form = ChannelForm::edit(&channel, &[]);
    let field = &form.fields()[form.row_of(ChannelField::TargetBranch)];
    let shown = format!("{field:?}");
    assert!(
        shown.contains("master (origin's default branch)"),
        "{shown}"
    );
    assert!(shown.contains("Its merge queue lands on master"), "{shown}");
}

fn open_edit(channel: &ChannelSummary) -> OpenForm {
    open(ChannelForm::edit(channel, &[]))
}
