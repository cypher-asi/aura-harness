use super::*;

const BOT: &str = "361822694+cypher-asi-aura[bot]@users.noreply.github.com";

fn user() -> GitHubAccount {
    GitHubAccount {
        login: "real-n3o".to_string(),
        id: 4242,
        name: Some("n3o".to_string()),
    }
}

fn inputs(user: Option<&GitHubAccount>, mode: CreditMode) -> CreditInputs<'_> {
    CreditInputs {
        code: Some("RUS207"),
        bot_email: Some(BOT),
        user,
        mode,
    }
}

#[test]
fn by_default_the_agent_authors_and_the_user_co_authors() {
    let user = user();
    let credit = CommitCredit::resolve(inputs(Some(&user), CreditMode::AgentAuthor));
    assert_eq!(
        credit.author,
        Some(GitPerson {
            name: "RUS207 (aura)".to_string(),
            email: BOT.to_string()
        })
    );
    assert_eq!(
        credit.message("Fix the parser"),
        "Fix the parser\n\nCo-authored-by: n3o <4242+real-n3o@users.noreply.github.com>\n"
    );
}

#[test]
fn the_modes_flip_or_drop_the_co_author() {
    let user = user();
    let flipped = CommitCredit::resolve(inputs(Some(&user), CreditMode::UserAuthor));
    assert_eq!(flipped.author.unwrap().email, user.noreply_email());
    assert_eq!(
        flipped.co_authors[0].signature(),
        format!("RUS207 (aura) <{BOT}>")
    );
    let off = CommitCredit::resolve(inputs(Some(&user), CreditMode::NoTrailer));
    assert!(off.co_authors.is_empty() && off.author.is_some());
    assert_eq!(off.message("x"), "x");
    assert_eq!(CreditMode::parse("user-author"), CreditMode::UserAuthor);
    assert_eq!(CreditMode::parse("anything"), CreditMode::AgentAuthor);
}

#[test]
fn without_the_users_account_nothing_is_invented() {
    for mode in [CreditMode::AgentAuthor, CreditMode::UserAuthor] {
        let credit = CommitCredit::resolve(inputs(None, mode));
        assert!(credit.co_authors.is_empty(), "{mode:?}");
        assert_eq!(credit.author.as_ref().unwrap().email, BOT);
    }
    let none = CommitCredit::resolve(CreditInputs {
        code: Some("RUS1"),
        bot_email: None,
        user: None,
        mode: CreditMode::AgentAuthor,
    });
    assert!(none.is_empty(), "commit as git would");
    let missing = CommitCredit::missing(CreditInputs {
        code: None,
        bot_email: None,
        user: None,
        mode: CreditMode::AgentAuthor,
    });
    assert_eq!(missing.len(), 2);
    assert!(missing[0].contains("Integrations panel"));
}

#[test]
fn a_trailer_already_there_is_not_added_again() {
    let user = user();
    let credit = CommitCredit::resolve(inputs(Some(&user), CreditMode::AgentAuthor));
    let once = credit.message("Fix it");
    assert_eq!(credit.message(&once), once);
    let shouty = "Fix it\n\nco-authored-by:   N3O <4242+REAL-N3O@users.noreply.github.com>";
    assert_eq!(credit.message(shouty), shouty);
    let signed = credit.message("Fix it\n\nSigned-off-by: a <a@b>");
    assert_eq!(
        signed,
        "Fix it\n\nSigned-off-by: a <a@b>\nCo-authored-by: n3o <4242+real-n3o@users.noreply.github.com>\n",
        "joins an existing trailer block"
    );
}

#[test]
fn the_author_is_never_also_a_co_author() {
    let mut credit = CommitCredit {
        author: Some(GitPerson {
            name: "A".to_string(),
            email: "a@x".to_string(),
        }),
        co_authors: Vec::new(),
    };
    credit.add_co_author(GitPerson {
        name: "again".to_string(),
        email: "A@X".to_string(),
    });
    let b = GitPerson {
        name: "B".to_string(),
        email: "b@x".to_string(),
    };
    credit.add_co_author(b.clone());
    credit.add_co_author(b);
    assert_eq!(credit.co_authors.len(), 1);
}

#[test]
fn a_display_name_falls_back_to_the_login() {
    let mut account = user();
    account.name = Some("  ".to_string());
    assert_eq!(account.person().name, "real-n3o");
}
