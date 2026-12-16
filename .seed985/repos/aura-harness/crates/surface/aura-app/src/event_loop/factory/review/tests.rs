use super::*;

#[test]
fn the_channel_hears_of_a_plan_and_of_its_revisions() {
    let first = ready_post("Login form", false);
    assert!(
        first.starts_with("Plan ready for your review: Login form."),
        "{first}"
    );
    assert!(first.contains("Proceed, edit or cancel"), "{first}");
    let again = ready_post("Login form", true);
    assert!(again.starts_with("Revised plan ready"), "{again}");
    for post in [first, again, CANCELLED_POST.to_string()] {
        assert!(
            post.chars().count() <= channels::surface::MAX_CHARS,
            "{post}"
        );
    }
}

#[test]
fn a_rewrite_names_the_plan_and_carries_the_users_version() {
    let prompt = rewrite_prompt(".aura/plans/login.plan.md", "\n# Login\n\n- Add the form\n");
    assert!(prompt.contains("`.aura/plans/login.plan.md`"), "{prompt}");
    assert!(prompt.contains("create_plan"), "{prompt}");
    assert!(
        prompt.ends_with("<edited_plan>\n# Login\n\n- Add the form\n</edited_plan>"),
        "{prompt}"
    );
    assert!(prompt.contains("start nothing"), "{prompt}");
}
