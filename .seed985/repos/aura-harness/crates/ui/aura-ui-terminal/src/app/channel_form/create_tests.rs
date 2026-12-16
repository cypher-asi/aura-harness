//! A new channel's defaults (no folder, no repo, in the cloud), the folder
//! it needs, and the repo it sends.

use super::tests::{chosen, focus, form, go, open, press, project, submit, with_folder};
use super::*;
use crate::app::form_modal::CreateForm;
use crate::events::ChannelRepoSetup;
use crossterm::event::KeyCode;

/// What a submit of `open` sends as its repo, or the field it refuses.
fn sent_repo(
    open: &mut crate::app::form_modal::OpenForm,
) -> Result<ChannelRepoSetup, Option<ChannelField>> {
    match submit(open)? {
        UiEvent::CreateChannel { repo, .. } => Ok(repo),
        other => panic!("expected a new channel, got {other:?}"),
    }
}

/// `with_folder` open with slug `zode` and the keys on the repo chooser,
/// moved on by `rights` presses of Right from "None".
fn on_repo(rights: usize) -> crate::app::form_modal::OpenForm {
    let mut open = open(with_folder());
    open.paste("zode");
    go(&mut open, ChannelField::Repo);
    for _ in 0..rights {
        assert!(press(&mut open, KeyCode::Right));
    }
    open
}

#[test]
fn a_new_channel_opens_with_no_folder_no_repo_and_in_the_cloud() {
    let form = ChannelForm::create(&[project("p1", "alpha"), project("p2", "beta")]);
    assert_eq!(chosen(&form), None);
    assert!(!form.is_new_project());
    assert_eq!(form.project_label(), CHOOSE_FOLDER);
    assert_eq!(form.repo_pick(), RepoPick::None);
    assert!(!form.is_focusable(ChannelField::RepoUrl));
    assert_eq!(form.placement(), PlacementView::Cloud);
    let rows = form.fields();
    let folder = &rows[form.row_of(ChannelField::Project)];
    assert_eq!(folder.detail.as_deref(), Some(FOLDER_HINT));
    assert_eq!(folder.error, None, "not red before a submit");
    assert!(rows[form.row_of(ChannelField::RepoUrl)].disabled);
}

#[test]
fn a_bad_slug_is_fixed_before_the_folder() {
    let mut form = ChannelForm::create(&[]);
    assert_eq!(form.submission().err(), Some(ChannelField::Slug));
    form.fields[0] = FieldText::at_end("zode");
    assert_eq!(form.submission().err(), Some(ChannelField::Project));
}

#[test]
fn a_submit_without_a_folder_is_refused_and_then_says_so() {
    let mut open = open(ChannelForm::create(&[project("p1", "alpha")]));
    open.paste("zode");
    assert_eq!(submit(&mut open).err(), Some(Some(ChannelField::Project)));
    assert_eq!(focus(&open), Some(ChannelField::Project));
    let row = form(&open).row_of(ChannelField::Project);
    let error = form(&open).fields()[row].error.clone();
    assert_eq!(error.as_deref(), Some(FOLDER_REQUIRED));

    // "New project" waiting for its project is still no folder.
    press(&mut open, KeyCode::Left);
    assert!(form(&open).is_new_project());
    assert_eq!(submit(&mut open).err(), Some(Some(ChannelField::Project)));

    press(&mut open, KeyCode::Right);
    press(&mut open, KeyCode::Right);
    assert_eq!(chosen(form(&open)), Some("p1"));
    assert_eq!(form(&open).fields()[row].error, None);
    assert!(submit(&mut open).is_ok());
}

#[test]
fn the_repo_chooser_cycles_none_existing_and_new_and_enables_the_url() {
    let mut open = on_repo(0);
    let mut seen = Vec::new();
    for _ in 0..3 {
        press(&mut open, KeyCode::Right);
        seen.push(form(&open).repo_pick());
    }
    assert_eq!(seen, [RepoPick::Existing, RepoPick::Init, RepoPick::None]);
    press(&mut open, KeyCode::Left);
    assert_eq!(form(&open).repo_pick(), RepoPick::Init);
    press(&mut open, KeyCode::Tab);
    assert_eq!(
        focus(&open),
        Some(ChannelField::RepoUrl),
        "the URL takes keys"
    );
}

#[test]
fn an_existing_repo_sends_its_url_expanded_or_none_for_the_folders_own() {
    for (typed, url) in [
        ("acme/site", Some("https://github.com/acme/site.git")),
        (
            "git@github.com:acme/site.git",
            Some("git@github.com:acme/site.git"),
        ),
        ("", None),
    ] {
        let mut open = on_repo(1);
        go(&mut open, ChannelField::RepoUrl);
        open.paste(typed);
        assert_eq!(
            sent_repo(&mut open),
            Ok(ChannelRepoSetup::Existing {
                url: url.map(str::to_string)
            }),
            "{typed:?}"
        );
    }
}

#[test]
fn a_new_repo_sends_its_origin_when_one_is_typed() {
    let mut open = on_repo(2);
    assert_eq!(
        sent_repo(&mut open),
        Ok(ChannelRepoSetup::Init { origin: None })
    );
    let mut open = on_repo(2);
    go(&mut open, ChannelField::RepoUrl);
    open.paste("acme/new-site");
    assert_eq!(
        sent_repo(&mut open),
        Ok(ChannelRepoSetup::Init {
            origin: Some("https://github.com/acme/new-site.git".to_string())
        })
    );
}

#[test]
fn a_refused_url_says_why_and_puts_the_cursor_on_it() {
    let mut open = on_repo(1);
    go(&mut open, ChannelField::RepoUrl);
    open.paste("not a url");
    let row = form(&open).row_of(ChannelField::RepoUrl);
    assert!(form(&open).fields()[row].error.is_some());
    go(&mut open, ChannelField::Slug);
    assert_eq!(sent_repo(&mut open), Err(Some(ChannelField::RepoUrl)));
}

#[test]
fn text_left_in_the_url_counts_only_while_a_repo_is_chosen() {
    let mut open = on_repo(1);
    go(&mut open, ChannelField::RepoUrl);
    open.paste("not a url");
    go(&mut open, ChannelField::Repo);
    press(&mut open, KeyCode::Left);
    assert_eq!(form(&open).repo_pick(), RepoPick::None);
    let row = form(&open).row_of(ChannelField::RepoUrl);
    assert_eq!(form(&open).fields()[row].error, None);
    open.focus(row);
    open.paste("more");
    assert_eq!(
        form(&open).text(ChannelField::RepoUrl),
        "not a url",
        "disabled"
    );
    assert_eq!(sent_repo(&mut open), Ok(ChannelRepoSetup::None));
}

#[test]
fn flipping_to_locally_sends_local() {
    let mut open = on_repo(0);
    go(&mut open, ChannelField::Placement);
    press(&mut open, KeyCode::Right);
    assert!(matches!(
        submit(&mut open),
        Ok(UiEvent::CreateChannel {
            placement: PlacementView::Local,
            ..
        })
    ));
}

#[test]
fn the_edit_form_has_no_repo_rows() {
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        ..ChannelSummary::default()
    };
    let form = ChannelForm::edit(&channel, &[]);
    let labels: Vec<String> = form.fields().into_iter().map(|f| f.label).collect();
    assert!(
        !labels.iter().any(|label| label.starts_with("Repo")),
        "{labels:?}"
    );
    assert_eq!(form.project_label(), "None");
}
