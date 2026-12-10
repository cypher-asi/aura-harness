//! `aura login`, `aura logout`, `aura whoami` and `aura auth`.

use std::io::Write;

use anyhow::Context;
use aura_auth::{
    sign_in_notice, AuthManager, LinkMode, LinkStatus, LinkedAccount, Owner, PendingLink,
    ProviderKind,
};
use colored::Colorize;

use crate::cli::{AuthCommand, AuthSubcommand, LoginArgs, LogoutArgs};

fn manager() -> anyhow::Result<AuthManager> {
    AuthManager::new().context("loading sign-in state")
}

fn parse_provider(raw: &str) -> anyhow::Result<ProviderKind> {
    if raw.trim().eq_ignore_ascii_case("zos") {
        anyhow::bail!("zOS sign-in was removed; `aura login` signs in with zID");
    }
    let kind: ProviderKind = raw.parse()?;
    if kind == ProviderKind::Local {
        anyhow::bail!("`local` needs no sign-in; use zid, claude, chatgpt or openrouter");
    }
    Ok(kind)
}

pub(crate) async fn cmd_login(args: LoginArgs) -> anyhow::Result<()> {
    let kind = parse_provider(&args.provider)?;
    let auth = manager()?;
    if kind == ProviderKind::Zid {
        return login_zid(&auth).await;
    }
    link_plan(&auth, kind, args.paste).await
}

async fn login_zid(auth: &AuthManager) -> anyhow::Result<()> {
    print!("Email: ");
    std::io::stdout().flush()?;
    let mut email = String::new();
    std::io::stdin().read_line(&mut email)?;
    let email = email.trim();
    if email.is_empty() {
        anyhow::bail!("Email cannot be empty");
    }
    let password = rpassword::prompt_password("Password: ")?;
    if password.is_empty() {
        anyhow::bail!("Password cannot be empty");
    }

    println!("{} Authenticating...", "▶".blue().bold());
    let session = auth.login_zid(email, &password).await?;
    println!(
        "{} Signed in with zID as {} (identity {})",
        "✓".green().bold(),
        session.email.green(),
        session.identity_id,
    );
    let local = auth.vault().links_for(&Owner::Local);
    if !local.is_empty() {
        let names: Vec<&str> = local.iter().map(|l| l.provider.label()).collect();
        println!(
            "{} {} linked while signed out. Run `aura auth move --to-zid` to attach {} to this account.",
            "ℹ".blue().bold(),
            names.join(" and "),
            if local.len() == 1 { "it" } else { "them" },
        );
    }
    Ok(())
}

async fn link_plan(auth: &AuthManager, kind: ProviderKind, paste: bool) -> anyhow::Result<()> {
    let pending = begin_plan_link(auth, kind, paste).await?;
    let link = finish_plan_link(auth, kind, pending).await?;
    print_plan_linked(auth, kind, &link);
    Ok(())
}

/// Starts the sign-in and shows the URL to open (opening it when it can).
async fn begin_plan_link(
    auth: &AuthManager,
    kind: ProviderKind,
    paste: bool,
) -> anyhow::Result<PendingLink> {
    if let Some(notice) = sign_in_notice(kind) {
        println!("{} {notice}", "!".yellow().bold());
    }
    let mode = if paste {
        LinkMode::Paste
    } else {
        LinkMode::Browser
    };
    let pending = auth.begin_link(kind, mode).await?;
    let url = pending.url().to_string();
    let opened = !pending.needs_paste() && aura_auth::open_browser(&url);
    println!(
        "{} {} to sign in to {}:\n\n  {url}\n",
        "▶".blue().bold(),
        if opened {
            "Opened your browser"
        } else {
            "Open this URL"
        },
        kind.label(),
    );
    if let Some(code) = pending.user_code() {
        println!("  Enter this code: {code}\n");
    }
    Ok(pending)
}

/// Waits for the browser, or reads the pasted code, and finishes the link.
async fn finish_plan_link(
    auth: &AuthManager,
    kind: ProviderKind,
    pending: PendingLink,
) -> anyhow::Result<LinkedAccount> {
    let link = if pending.needs_paste() {
        if kind == ProviderKind::OpenRouter {
            print!("Paste the code shown after sign-in (or an sk-or- API key): ");
        } else {
            print!("Paste the code shown after sign-in: ");
        }
        std::io::stdout().flush()?;
        let mut code = String::new();
        std::io::stdin().read_line(&mut code)?;
        auth.finish_link(pending, Some(code.trim())).await?
    } else if pending.user_code().is_some() {
        println!("Waiting for that code to be approved (Ctrl+C to cancel)...");
        auth.finish_link(pending, None).await?
    } else {
        println!(
            "Waiting for the browser to finish (Ctrl+C to cancel; on another machine use `aura login {} --paste`)...",
            kind.id()
        );
        auth.finish_link(pending, None).await?
    };
    Ok(link)
}

fn print_plan_linked(auth: &AuthManager, kind: ProviderKind, link: &LinkedAccount) {
    println!(
        "{} {} linked to {}",
        "✓".green().bold(),
        kind.label(),
        owner_label(&auth.owner()),
    );
    println!("  {}", describe_link(link));
    let accounts = auth.links_of(kind).len();
    if accounts > 1 {
        println!(
            "  {accounts} {} accounts are linked: each conversation runs on the one with the \
             most usage left, and moves to another when it nears a limit.",
            kind.label()
        );
    }
    if kind == ProviderKind::OpenRouter {
        println!(
            "  Pick an `openrouter/<vendor>/<model>` model with /model; those turns bill your \
             OpenRouter credits, not Aura."
        );
    } else if link.plan_enabled {
        println!(
            "  Pick a `{}/…` model with /model; those turns bill your plan, not Aura.",
            kind.id()
        );
    }
}

pub(crate) async fn cmd_logout(args: LogoutArgs) -> anyhow::Result<()> {
    let auth = manager()?;
    if args.all {
        for link in auth.links() {
            auth.unlink(link.provider, Some(&link.id)).await?;
            println!("{} {} unlinked", "✓".green().bold(), link_name(&link));
        }
        return logout_zid(&auth).await;
    }
    let kind = parse_provider(&args.provider)?;
    if kind == ProviderKind::Zid {
        return logout_zid(&auth).await;
    }
    match (
        auth.unlink(kind, args.account.as_deref()).await?,
        args.account,
    ) {
        (Some(link), _) => println!("{} {} unlinked", "✓".green().bold(), link_name(&link)),
        (None, Some(account)) => println!(
            "{} No {} account matches {account}",
            "ℹ".blue().bold(),
            kind.label()
        ),
        (None, None) => println!("{} No {} plan is linked", "ℹ".blue().bold(), kind.label()),
    }
    Ok(())
}

/// `Claude (a@x.com)`, or the provider alone for a link with no email.
fn link_name(link: &LinkedAccount) -> String {
    match link.label.as_str() {
        "" => link.provider.label().to_string(),
        label => format!("{} ({label})", link.provider.label()),
    }
}

async fn logout_zid(auth: &AuthManager) -> anyhow::Result<()> {
    let had_links = !auth.links().is_empty();
    auth.logout_zid().await?;
    println!("{} Logged out", "✓".green().bold());
    if had_links {
        println!("  Linked plans stay with your zID account and return when you log in again.");
    }
    Ok(())
}

pub(crate) async fn cmd_whoami() -> anyhow::Result<()> {
    let auth = manager()?;
    auth.refresh_plan_tiers().await;
    println!("{}", "Authentication".cyan().bold());
    match auth.vault().zid_session() {
        Some(session) => {
            println!("  zID:      {}", session.email);
            println!("  Identity: {}", session.identity_id);
            println!(
                "  Since:   {}",
                session.created_at.format("%Y-%m-%d %H:%M UTC")
            );
        }
        None => println!("  Not signed in. Run `aura login` to sign in with zID."),
    }
    println!("{}", "Plans".cyan().bold());
    let book = plan_book();
    let now = aura_core_types::time::now_ms() / 1000;
    for kind in auth.subscription_kinds() {
        let links = auth.links_of(kind);
        if links.is_empty() {
            println!(
                "  {}: not linked. Run `aura login {}`.",
                kind.label(),
                kind.id()
            );
        }
        for (place, link) in links.iter().enumerate() {
            let place = if links.len() > 1 {
                format!("{}. ", place + 1)
            } else {
                String::new()
            };
            let usage = (book.status(&link.id))
                .and_then(|status| aura_model::plan_pool::usage_text(&status, now))
                .map(|usage| format!(" ({usage})"))
                .unwrap_or_default();
            println!("  {place}{}{usage}", describe_link(link));
        }
        if links.len() > 1 {
            println!(
                "     Calls go to the account with the most usage left; `aura logout {} <email \
                 or number>` unlinks one.",
                kind.id()
            );
        }
    }
    Ok(())
}

/// What this machine's aura processes learned of the linked plan
/// accounts' usage (`AURA_HOME/plan_status.json`).
fn plan_book() -> aura_model::PlanBook {
    aura_config::AuraHome::resolve().map_or_else(
        |_| aura_model::PlanBook::in_memory(),
        |home| aura_model::PlanBook::at(home.path.join(aura_model::plan_pool::PLAN_STATUS_FILE)),
    )
}

pub(crate) fn cmd_auth(command: &AuthCommand) -> anyhow::Result<()> {
    match command.action {
        AuthSubcommand::Move { to_zid: _ } => {
            let auth = manager()?;
            let moved = auth.move_local_links_to_zid()?;
            println!(
                "{} Moved {moved} plan link{} to {}",
                "✓".green().bold(),
                if moved == 1 { "" } else { "s" },
                owner_label(&auth),
            );
            Ok(())
        }
    }
}

fn owner_label(auth: &AuthManager) -> String {
    match auth.owner() {
        Owner::Local => "this machine (not signed in to zID)".to_string(),
        Owner::Zid { .. } => auth.vault().zid_session().map_or_else(
            || "your zID account".to_string(),
            |s| format!("zID account {}", s.email),
        ),
    }
}

fn describe_link(link: &LinkedAccount) -> String {
    let account = if link.label.is_empty() {
        String::new()
    } else {
        format!(" as {}", link.label)
    };
    let status = match &link.status {
        LinkStatus::Active if link.plan_enabled => "active".to_string(),
        LinkStatus::Active => "signed in, but the plan is not enabled for this app".to_string(),
        LinkStatus::ReauthRequired { reason } => {
            format!("run `aura login {}` again ({reason})", link.provider.id())
        }
    };
    format!("{}: linked{account} — {status}", link.plan_name())
}
