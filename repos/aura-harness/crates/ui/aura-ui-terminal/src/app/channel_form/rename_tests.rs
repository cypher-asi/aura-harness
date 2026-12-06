//! Renaming a channel from its edit form: the slug it sends, and the
//! slugs it refuses before the session does.

use super::*;
use crate::app::form_modal::CreateForm;

fn zode() -> ChannelSummary {
    ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        title: "Zode".into(),
        ..ChannelSummary::default()
    }
}

/// The edit form of `#zode` with `slug` typed over its slug.
fn renamed(slug: &str) -> ChannelForm {
    let mut form = ChannelForm::edit(&zode(), &[]);
    form.fields[ChannelField::Slug.index()] = FieldText::at_end(slug);
    form
}

/// What the form says under its slug.
fn slug_error(form: &ChannelForm) -> Option<String> {
    form.fields()[ChannelField::Slug.index()].error.clone()
}

#[test]
fn the_edit_form_sends_the_new_slug() {
    let form = renamed("grid");
    assert_eq!(slug_error(&form), None);
    assert!(matches!(
        form.submission(),
        Ok(UiEvent::UpdateChannel { channel_id, slug, title, .. })
            if channel_id == "c1" && slug == "grid" && title == "Zode"
    ));
    assert!(matches!(
        ChannelForm::edit(&zode(), &[]).submission(),
        Ok(UiEvent::UpdateChannel { slug, .. }) if slug == "zode"
    ));
}

#[test]
fn an_invalid_slug_is_refused_in_the_edit_form() {
    for bad in [
        "",
        "Bad",
        "under_score",
        "two words",
        &"a".repeat(MAX_SLUG + 1),
    ] {
        let form = renamed(bad);
        assert!(
            matches!(form.submission(), Err(ChannelField::Slug)),
            "{bad:?}"
        );
        let shown = (!bad.is_empty()).then(|| SLUG_HINT.to_string());
        assert_eq!(slug_error(&form), shown, "{bad:?}");
    }
}

#[test]
fn another_listed_channels_slug_is_refused_as_it_is_typed() {
    let mut form = renamed("grid");
    form.set_taken(vec!["grid".into(), "mesh".into()]);
    assert_eq!(slug_error(&form), Some(taken_reason("grid")));
    assert!(matches!(form.submission(), Err(ChannelField::Slug)));
    form.fields[ChannelField::Slug.index()] = FieldText::at_end("grid-2");
    assert_eq!(slug_error(&form), None);
    assert!(form.submission().is_ok());

    let mut create = ChannelForm::default();
    create.set_taken(vec!["grid".into()]);
    create.fields[ChannelField::Slug.index()] = FieldText::at_end("grid");
    assert!(matches!(create.submission(), Err(ChannelField::Slug)));
}

#[test]
fn a_slug_the_session_refused_says_why_while_it_is_typed() {
    let mut form = renamed("old");
    form.refuse_slug("old".into(), "#old belongs to an archived channel".into());
    assert_eq!(
        slug_error(&form).as_deref(),
        Some("#old belongs to an archived channel")
    );
    assert!(matches!(form.submission(), Err(ChannelField::Slug)));
    form.fields[ChannelField::Slug.index()] = FieldText::at_end("new");
    assert_eq!(slug_error(&form), None);
    assert!(form.edits("c1") && !form.edits("c2"));
}

#[test]
fn an_edit_with_no_title_falls_back_to_the_new_slug() {
    let channel = ChannelSummary {
        title: String::new(),
        ..zode()
    };
    let mut form = ChannelForm::edit(&channel, &[]);
    form.fields[ChannelField::Slug.index()] = FieldText::at_end("grid");
    assert!(matches!(
        form.submission(),
        Ok(UiEvent::UpdateChannel { title, .. }) if title == "grid"
    ));
}
