//! cf2f5c9476 sends just the linked pack, not the original candidate. Rebuild
//! its exact Git object (commit-tree may advance both dates during the lease).
//! Never accept an unchecked assertion that a different SHA is equivalent.
use super::*;
use sha1::{Digest, Sha1};

pub(super) fn verify(raw: &str, reference: &str, member: &str) -> Result<u64> {
    let (headers, body) = raw.split_once("\n\n").context("missing message")?;
    let mut fields = headers.lines();
    ensure!(fields
        .next()
        .and_then(|s| s.strip_prefix("tree "))
        .is_some_and(oid));
    let head = fields
        .next()
        .and_then(|s| s.strip_prefix("parent "))
        .context("missing parent")?;
    ensure!(oid(head));
    let mut author = fields.next().context("missing author")?;
    if let Some(previous) = author.strip_prefix("parent ") {
        ensure!(oid(previous) && previous != head);
        author = fields.next().context("missing author")?;
    }
    let date = author
        .strip_prefix("author aura <aura@localhost> ")
        .context("unexpected identity")?;
    ensure!(
        fields.next() == Some(format!("committer aura <aura@localhost> {date}").as_str())
            && fields.next().is_none()
    );
    let branch = reference
        .strip_prefix(&format!("refs/aura/wip/{member}/"))
        .context("wrong namespace")?;
    ensure!(!branch.is_empty());
    let expected=format!("aura checkpoint of {branch}\n\nAura-Member: {member}\nAura-Branch: {branch}\nAura-Head: {head}\nAura-Time: ");
    let mut rest = body
        .strip_prefix(&expected)
        .context("wrong checkpoint trailers")?
        .lines();
    let time = rest.next().context("missing time")?.parse::<u64>()?;
    ensure!(
        time > 0
            && time / 1000 <= now()? + 120
            && rest.all(|line| line.starts_with("Aura-Flagged: "))
    );
    Ok(time)
}

pub(super) fn candidate(
    raw: &str,
    published: &str,
    original: &str,
    previous: Option<&str>,
) -> Result<()> {
    let mut lines = raw.splitn(4, '\n');
    let tree = lines.next().context("tree")?;
    let head = lines.next().context("head")?;
    let third = lines.next().context("author or parent")?;
    let Some(parent) = previous else {
        ensure!(third.starts_with("author ") && published == original);
        return Ok(());
    };
    ensure!(third == format!("parent {parent}"));
    let (authors, body) = lines
        .next()
        .and_then(|s| s.split_once("\n\n"))
        .context("identity")?;
    let date = authors
        .lines()
        .next()
        .and_then(|s| s.strip_prefix("author aura <aura@localhost> "))
        .context("date")?;
    let (seconds, zone) = date.split_once(' ').context("zone")?;
    let end = seconds.parse::<u64>()?;
    for start in end.saturating_sub(120)..=end {
        let identities = authors.replace(date, &format!("{start} {zone}"));
        let data = format!("{tree}\n{head}\n{identities}\n\n{body}");
        let digest = Sha1::digest(format!("commit {}\0{data}", data.len()));
        if format!("{digest:x}") == original {
            return Ok(());
        }
    }
    anyhow::bail!("linked checkpoint differs from candidate")
}
