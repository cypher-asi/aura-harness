//! Names of machines, ledger agents, snapshots and labels.
//!
//! Machine names become DNS labels (`<name>.boxd.sh`), so they are
//! lowercase ASCII letters, digits and `-`, at most 63 characters, and
//! never start or end with `-`.

use aura_core_auth::{Owner, ProviderKind};
use aura_core_types::AgentId;

/// Label every machine of this install carries, with the install id.
pub const LABEL_INSTALL: &str = "aura.install";
/// Label naming the agent a machine runs (hex id).
pub const LABEL_AGENT: &str = "aura.agent";
/// Label naming the project a machine works on.
pub const LABEL_PROJECT: &str = "aura.project";
/// Label naming the owner tag of the user a machine belongs to.
pub const LABEL_OWNER: &str = "aura.owner";
/// Label naming what a machine is for: `agent` or `builder`.
pub const LABEL_ROLE: &str = "aura.role";
/// [`LABEL_ROLE`] of agent machines.
pub const ROLE_AGENT: &str = "agent";
/// [`LABEL_ROLE`] of a member's machine kept for recovery after its
/// agent left it: no orphan sweep or claim takes it.
pub const ROLE_KEPT: &str = "kept";
/// Label of a kept machine: until when, Unix seconds (boxd deletes it
/// then).
pub const LABEL_KEPT_UNTIL: &str = "aura.kept-until";
/// Label of a kept machine: the name it had while in use.
pub const LABEL_KEPT_FROM: &str = "aura.kept-from";
/// [`LABEL_ROLE`] of snapshot builders.
pub const ROLE_BUILDER: &str = "builder";
/// [`LABEL_ROLE`] of a cloud hub's own machine (`HUB1`): the fleet never
/// acts on it, and no orphan sweep takes it.
pub const ROLE_HUB: &str = "hub";

/// The owner as it may appear outside this machine: 8 hex characters of
/// `blake3("aura-owner:" + owner)`. Machine labels, secret names, ledger
/// rows and logs carry this, never the user id or email.
#[must_use]
pub fn owner_tag(owner: &Owner) -> String {
    let hash = blake3::hash(format!("aura-owner:{owner}").as_bytes());
    hash.to_hex()[..8].to_string()
}

/// Whether owner tags `left` and `right` are one person on this computer,
/// given who is signed in as `current`.
///
/// Equal tags match. After a zOS sign-in, this computer's local-profile
/// tag also matches that user, so a machine placed while signed out can
/// still be woken, killed and mailed. Signed out, only equal tags match.
/// Two zOS users never match.
#[must_use]
pub fn one_operator(current: &Owner, left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let Owner::Zid { .. } = current else {
        return false;
    };
    let local = owner_tag(&Owner::Local);
    let mine = owner_tag(current);
    (left == local && right == mine) || (left == mine && right == local)
}

/// The plans whose tokens cloud machines can use, in a fixed order.
pub const PLAN_KINDS: [ProviderKind; 3] = [
    ProviderKind::Claude,
    ProviderKind::Chatgpt,
    ProviderKind::OpenRouter,
];

/// Name of the boxd secret holding `owner_tag`'s `kind` plan token for
/// install `install`: `AURA_<owner8>_<install6>_CLAUDE`. `None` for
/// providers that are not plans ([`PLAN_KINDS`]).
#[must_use]
pub fn plan_secret(owner_tag: &str, install: &str, kind: ProviderKind) -> Option<String> {
    let suffix = match kind {
        ProviderKind::Claude => "CLAUDE",
        ProviderKind::Chatgpt => "CHATGPT",
        ProviderKind::OpenRouter => "OPENROUTER",
        ProviderKind::Local | ProviderKind::Zid => return None,
    };
    let clean = |raw: &str, len: usize| -> String {
        raw.chars()
            .filter(char::is_ascii_alphanumeric)
            .take(len)
            .collect::<String>()
            .to_ascii_uppercase()
    };
    Some(format!(
        "AURA_{}_{}_{suffix}",
        clean(owner_tag, 8),
        clean(install, 6)
    ))
}

/// The most accounts of one plan a cloud machine routes between, each in a
/// secret of its own.
pub const MAX_PLAN_ACCOUNTS: usize = 4;

/// How many account secrets of `kind` an owner has: [`MAX_PLAN_ACCOUNTS`]
/// for a plan that may have several accounts, else one.
#[must_use]
pub const fn plan_slots(kind: ProviderKind) -> usize {
    if kind.allows_several() {
        MAX_PLAN_ACCOUNTS
    } else {
        1
    }
}

/// Name of the boxd secret holding the token of `owner_tag`'s account in
/// `slot` (from 0) of the `kind` plan: slot 0 is [`plan_secret`], the one
/// name older nodes use; slot 1 on is `AURA_<owner8>_<install6>_2_CLAUDE`
/// and so on. `None` past the plan's [`plan_slots`].
#[must_use]
pub fn plan_slot_secret(
    owner_tag: &str,
    install: &str,
    kind: ProviderKind,
    slot: usize,
) -> Option<String> {
    let name = plan_secret(owner_tag, install, kind)?;
    if slot == 0 {
        return Some(name);
    }
    if slot >= plan_slots(kind) {
        return None;
    }
    let (head, suffix) = name.rsplit_once('_')?;
    Some(format!("{head}_{}_{suffix}", slot + 1))
}

/// Whether `name` is one of `owner_tag`'s plan secrets (any install).
#[must_use]
pub fn is_plan_secret_of(name: &str, owner_tag: &str) -> bool {
    let prefix = format!("AURA_{}_", owner_tag.to_ascii_uppercase());
    name.starts_with(&prefix)
        && ["_CLAUDE", "_CHATGPT", "_OPENROUTER"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

/// Name of the boxd secret holding `owner_tag`'s host-bound vault entry
/// exported as `env`, for install `install`: `AURAV_<owner8>_<install6>_<ENV>`.
/// Its own prefix keeps it apart from plan secrets whatever `env` ends
/// in.
#[must_use]
pub fn vault_secret(owner_tag: &str, install: &str, env: &str) -> String {
    let clean = |raw: &str, len: usize| -> String {
        raw.chars()
            .filter(char::is_ascii_alphanumeric)
            .take(len)
            .collect::<String>()
            .to_ascii_uppercase()
    };
    let env: String = env
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<String>()
        .to_ascii_uppercase();
    format!("AURAV_{}_{}_{env}", clean(owner_tag, 8), clean(install, 6))
}

/// Whether `name` is one of `owner_tag`'s vault secrets (any install).
#[must_use]
pub fn is_vault_secret_of(name: &str, owner_tag: &str) -> bool {
    let owner: String = owner_tag
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect::<String>()
        .to_ascii_uppercase();
    name.starts_with(&format!("AURAV_{owner}_"))
}

/// The repository as it may appear outside this machine: 8 hex
/// characters of `blake3("aura-repo:" + owner/name)`, case-insensitive
/// (GitHub names are).
#[must_use]
pub fn repo_tag(full_name: &str) -> String {
    let hash = blake3::hash(format!("aura-repo:{}", full_name.to_ascii_lowercase()).as_bytes());
    hash.to_hex()[..8].to_string()
}

/// Name of the boxd secret holding install `install`'s GitHub token for
/// the repository `full_name` (`owner/name`): `AURA_GH_<install6>_<repo8>`.
/// Every owner's machines in that repository's projects share it.
#[must_use]
pub fn repo_secret(install: &str, full_name: &str) -> String {
    repo_secret_with("AURA_GH_", install, full_name)
}

/// Name of the boxd secret holding install `install`'s read-only
/// (`contents: read`) GitHub token for `full_name`, for machines that
/// only fetch: `AURA_GHR_<install6>_<repo8>`.
#[must_use]
pub fn repo_read_secret(install: &str, full_name: &str) -> String {
    repo_secret_with("AURA_GHR_", install, full_name)
}

/// Name of the boxd secret holding install `install`'s GitHub token for
/// `full_name`'s merge queue runner (a member's permissions and workflows
/// write, which members' tokens lack): `AURA_GHQ_<install6>_<repo8>`.
#[must_use]
pub fn repo_land_secret(install: &str, full_name: &str) -> String {
    repo_secret_with("AURA_GHQ_", install, full_name)
}

fn repo_secret_with(prefix: &str, install: &str, full_name: &str) -> String {
    let install: String = install
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(6)
        .collect();
    format!(
        "{prefix}{}_{}",
        install.to_ascii_uppercase(),
        repo_tag(full_name).to_ascii_uppercase()
    )
}

/// Whether `name` is a repository secret ([`repo_secret`],
/// [`repo_read_secret`] or [`repo_land_secret`], any install).
#[must_use]
pub fn is_repo_secret(name: &str) -> bool {
    let Some(rest) = ["AURA_GH_", "AURA_GHR_", "AURA_GHQ_"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
    else {
        return false;
    };
    let Some((install, repo)) = rest.split_once('_') else {
        return false;
    };
    !install.is_empty()
        && install.len() <= 6
        && install.chars().all(|c| c.is_ascii_alphanumeric())
        && repo.len() == 8
        && repo.chars().all(|c| c.is_ascii_hexdigit())
}

/// ZNS id of the ledger agent holding an owner's plan-sync rows.
#[must_use]
pub fn owner_ledger(owner_tag: &str) -> String {
    format!("0://cloud/owner/{owner_tag}")
}

/// Name of the base snapshot (toolchains and the aura binary).
pub const BASE_SNAPSHOT: &str = "aura-base";

/// An agent's hex id as log lines name it: its first 16 digits, as
/// `AgentId` displays.
#[must_use]
pub fn short_hex(hex: &str) -> &str {
    hex.get(..16).unwrap_or(hex)
}

/// Longest DNS label.
const MAX_LABEL: usize = 63;

/// `raw` as a DNS label fragment: lowercase, runs of anything else
/// turned into one `-`, trimmed of `-`.
#[must_use]
pub fn dns_fragment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let ch = ch.to_ascii_lowercase();
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            out.push(ch);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn label(parts: &[&str]) -> String {
    let joined = parts
        .iter()
        .map(|part| dns_fragment(part))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let mut cut: String = joined.chars().take(MAX_LABEL).collect();
    while cut.ends_with('-') {
        cut.pop();
    }
    cut
}

/// Machine name for an agent: `aura-<code>-<4 hex of its id>`, e.g.
/// `aura-re36-3f9c`. Without a code, `aura-agent-<4 hex>`.
#[must_use]
pub fn machine_name(code: Option<&str>, agent_id: &AgentId) -> String {
    let hex = agent_id.to_hex();
    let short = &hex[..4.min(hex.len())];
    let code = code
        .map(dns_fragment)
        .filter(|code| !code.is_empty())
        .unwrap_or_else(|| "agent".to_string());
    label(&["aura", &code, short])
}

/// The name machine `name` is kept under from `now_ms` on, leaving
/// `name` free for a new machine of its agent:
/// `<name>-kept-<hex seconds>`, `name` cut so it stays a DNS label.
#[must_use]
pub fn kept_name(name: &str, now_ms: u64) -> String {
    let suffix = format!("kept-{:x}", now_ms / 1000);
    let room = MAX_LABEL.saturating_sub(suffix.len() + 1);
    let base: String = name.chars().take(room).collect();
    format!("{}-{suffix}", base.trim_end_matches('-'))
}

/// Name of a snapshot builder machine.
#[must_use]
pub fn builder_name(snapshot: &str, nonce: &str) -> String {
    label(&[snapshot, "build", nonce])
}

/// Snapshot name for a project: `aura-proj-<project id>`.
#[must_use]
pub fn project_snapshot(project_id: &str) -> String {
    let id: String = dns_fragment(project_id).chars().take(24).collect();
    label(&["aura", "proj", &id])
}

/// ZNS id of the ledger agent holding a cloud agent's machine rows.
#[must_use]
pub fn machine_ledger(agent_zns: &str) -> String {
    format!("0://cloud/vm/{}", agent_zns.trim_start_matches("0://"))
}

/// ZNS id of the ledger agent holding a project's snapshot builds.
#[must_use]
pub fn project_ledger(project_id: &str) -> String {
    format!("0://cloud/project/{project_id}")
}

/// Label selector matching every machine of `install`.
#[must_use]
pub fn install_selector(install: &str) -> String {
    format!("{LABEL_INSTALL}={install}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_names_are_dns_labels() {
        let id = AgentId::new([0x3f; 32]);
        assert_eq!(machine_name(Some("RE36"), &id), "aura-re36-3f3f");
        assert_eq!(machine_name(None, &id), "aura-agent-3f3f");
        assert_eq!(machine_name(Some("--"), &id), "aura-agent-3f3f");
        let long = "x".repeat(100);
        let name = machine_name(Some(&long), &id);
        assert!(name.len() <= 63, "{name}");
        assert!(!name.ends_with('-'));
    }

    #[test]
    fn a_kept_machine_frees_its_name_and_stays_a_dns_label() {
        assert_eq!(
            kept_name("aura-re36-3f3f", 0x10_000 * 1000),
            "aura-re36-3f3f-kept-10000"
        );
        let long = format!("{}-", "x".repeat(70));
        let kept = kept_name(&long, 1_700_000_000_000);
        assert!(kept.len() <= 63, "{kept}");
        assert!(kept.ends_with("-kept-6553f100"), "{kept}");
        assert!(!kept.contains("--"), "{kept}");
    }

    #[test]
    fn owner_tags_hide_the_user_and_name_their_secrets() {
        let alice = Owner::Zid {
            user_id: "user-alice".into(),
        };
        let bob = Owner::Zid {
            user_id: "user-bob".into(),
        };
        let tag = owner_tag(&alice);
        assert_eq!(tag.len(), 8);
        assert_eq!(tag, owner_tag(&alice), "stable");
        assert_ne!(tag, owner_tag(&bob));
        assert_ne!(tag, owner_tag(&Owner::Local));
        assert!(!tag.contains("alice"));
        let local = owner_tag(&Owner::Local);
        assert!(one_operator(&alice, &tag, &local));
        assert!(one_operator(&alice, &local, &tag));
        assert!(one_operator(&Owner::Local, &local, &local));
        assert!(!one_operator(&Owner::Local, &tag, &local));
        assert!(!one_operator(&alice, &tag, &owner_tag(&bob)));
        let name = plan_secret(&tag, "ab12cd-ef", ProviderKind::Claude).expect("plan");
        assert_eq!(
            name,
            format!("AURA_{}_AB12CD_CLAUDE", tag.to_ascii_uppercase())
        );
        assert!(is_plan_secret_of(&name, &tag));
        assert!(!is_plan_secret_of(&name, &owner_tag(&bob)));
        assert_eq!(plan_secret(&tag, "i", ProviderKind::Zid), None);
        assert_eq!(owner_ledger(&tag), format!("0://cloud/owner/{tag}"));

        let slot = |kind, slot| plan_slot_secret(&tag, "ab12cd-ef", kind, slot);
        assert_eq!(
            slot(ProviderKind::Claude, 0).as_deref(),
            Some(name.as_str())
        );
        let second = slot(ProviderKind::Claude, 1).expect("a second account");
        assert_eq!(
            second,
            format!("AURA_{}_AB12CD_2_CLAUDE", tag.to_ascii_uppercase())
        );
        assert!(is_plan_secret_of(&second, &tag), "older nodes take it");
        assert!(slot(ProviderKind::Chatgpt, MAX_PLAN_ACCOUNTS - 1).is_some());
        assert_eq!(slot(ProviderKind::Claude, MAX_PLAN_ACCOUNTS), None);
        assert_eq!(slot(ProviderKind::OpenRouter, 1), None, "one key");
    }

    #[test]
    fn repo_secrets_name_the_install_and_hide_the_repo() {
        let name = repo_secret("ab12cd34ef56", "Cypher-ASI/aura-harness");
        assert_eq!(name, repo_secret("ab12cd34ef56", "cypher-asi/AURA-harness"));
        assert!(name.starts_with("AURA_GH_AB12CD_"), "{name}");
        assert!(!name.to_ascii_lowercase().contains("aura-harness"));
        assert_eq!(name.len(), "AURA_GH_AB12CD_".len() + 8);
        assert!(is_repo_secret(&name));
        assert_ne!(name, repo_secret("ab12cd34ef56", "cypher-asi/other"));
        assert_ne!(name, repo_secret("ffffff", "cypher-asi/aura-harness"));
        let alice = owner_tag(&Owner::Zid {
            user_id: "alice".into(),
        });
        let plan = plan_secret(&alice, "ab12cd", ProviderKind::Claude).expect("plan");
        assert!(!is_repo_secret(&plan));
        assert!(!is_plan_secret_of(&name, &alice));
        for not in [
            "AURA_GH_",
            "AURA_GH_AB12CD",
            "AURA_GH_AB12CD_xyz",
            "GH_AB_12345678",
        ] {
            assert!(!is_repo_secret(not), "{not}");
        }
    }

    #[test]
    fn read_secrets_are_repo_secrets_apart_from_the_write_one() {
        let read = repo_read_secret("ab12cd34ef56", "Cypher-ASI/aura-harness");
        let write = repo_secret("ab12cd34ef56", "cypher-asi/aura-harness");
        assert_eq!(
            read,
            format!("AURA_GHR_{}", write.trim_start_matches("AURA_GH_"))
        );
        assert!(is_repo_secret(&read), "the node takes it as git's env");
        for not in ["AURA_GHR_", "AURA_GHR_AB12CD", "AURA_GHR_AB12CD_xyz"] {
            assert!(!is_repo_secret(not), "{not}");
        }
    }

    #[test]
    fn land_secrets_are_repo_secrets_apart_from_the_members_one() {
        let land = repo_land_secret("ab12cd34ef56", "Cypher-ASI/aura-harness");
        let write = repo_secret("ab12cd34ef56", "cypher-asi/aura-harness");
        let tail = write.trim_start_matches("AURA_GH_");
        assert_eq!(land, format!("AURA_GHQ_{tail}"));
        assert!(is_repo_secret(&land), "the node takes it as git's env");
        for not in ["AURA_GHQ_", "AURA_GHQ_AB12CD", "AURA_GHQ_AB12CD_xyz"] {
            assert!(!is_repo_secret(not), "{not}");
        }
        assert!(!is_repo_secret(&format!("AURA_GHX_{tail}")));
    }

    #[test]
    fn a_short_hex_is_what_an_agent_id_displays() {
        let id = AgentId::new([0x3f; 32]);
        assert_eq!(short_hex(&id.to_hex()), id.to_string());
        assert_eq!(short_hex("3f3f"), "3f3f");
    }

    #[test]
    fn fragments_collapse_odd_characters() {
        assert_eq!(dns_fragment("My Project!! v2"), "my-project-v2");
        assert_eq!(dns_fragment("ÄÖ"), "");
    }

    #[test]
    fn ledger_and_snapshot_names() {
        assert_eq!(
            machine_ledger("0://terminal/re36"),
            "0://cloud/vm/terminal/re36"
        );
        assert_eq!(project_ledger("p1"), "0://cloud/project/p1");
        assert_eq!(project_snapshot("01HX_ABC"), "aura-proj-01hx-abc");
        assert_eq!(install_selector("i1"), "aura.install=i1");
        assert_eq!(builder_name("aura-base", "ab12"), "aura-base-build-ab12");
    }
}
