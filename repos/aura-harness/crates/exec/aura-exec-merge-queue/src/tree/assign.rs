//! Which leaf a new entry goes to: the one whose entries change the same
//! folders, so they are chained (and conflict, or break each other)
//! there rather than at the root; else the one with least to do.
//!
//! An entry's folders are those of the files it changes
//! ([`crate::MergeEntry::files`]), at most [`AREA_DEPTH`] deep: a crate's
//! own folder in a workspace like `repos/<repo>/crates/<layer>/<crate>`.
//! Generated files and changelog fragments don't count: every entry
//! changes them, and the queue merges them by itself.

use crate::resolve::Generated;
use std::collections::BTreeSet;

/// Most folders deep an area goes.
pub const AREA_DEPTH: usize = 5;
/// The folder changelog fragments live in, at any depth.
const FRAGMENTS: &str = "changelog.d";

/// The folders `files` change, as areas; generated files and changelog
/// fragments left out.
#[must_use]
pub fn areas(files: &[String]) -> BTreeSet<String> {
    files
        .iter()
        .filter(|path| Generated::of(path).is_none())
        .filter(|path| !path.split('/').any(|part| part == FRAGMENTS))
        .map(|path| area(path))
        .collect()
}

/// The area of the file at `path`: its folder, at most [`AREA_DEPTH`]
/// deep; `""` for a file at the top.
#[must_use]
pub fn area(path: &str) -> String {
    let folders: Vec<&str> = path.split('/').collect();
    let depth = folders.len().saturating_sub(1).min(AREA_DEPTH);
    folders.get(..depth).unwrap_or_default().join("/")
}

/// What a leaf holds when a new entry is placed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeafLoad {
    /// Entries it holds: waiting, being checked or narrowed down, passed
    pub entries: usize,
    /// The areas its entries change
    pub areas: BTreeSet<String>,
}

/// The leaf of `leaves` an entry changing `areas` goes to, for groups of
/// `group`; `None` when every leaf holds [`super::BACKLOG`] entries.
///
/// The leaf sharing the most areas with it, unless that leaf holds more
/// than twice the mean (and more than a group): one area's entries
/// mustn't pile onto one leaf while the others wait. Else, and when none
/// shares any, the leaf holding fewest; the first of equals.
#[must_use]
pub fn choose(areas: &BTreeSet<String>, leaves: &[LeafLoad], group: usize) -> Option<usize> {
    let open: Vec<(usize, &LeafLoad)> = leaves
        .iter()
        .enumerate()
        .filter(|(_, leaf)| leaf.entries < super::BACKLOG)
        .collect();
    let total: usize = leaves.iter().map(|leaf| leaf.entries).sum();
    let busy = (2 * total / leaves.len().max(1)).max(group);
    let shared = |leaf: &LeafLoad| leaf.areas.intersection(areas).count();
    let sharing = open
        .iter()
        .filter(|(_, leaf)| shared(leaf) > 0 && leaf.entries <= busy)
        .max_by(|(a, x), (b, y)| {
            shared(x)
                .cmp(&shared(y))
                .then(y.entries.cmp(&x.entries))
                .then(b.cmp(a))
        });
    let least = || open.iter().min_by_key(|(k, leaf)| (leaf.entries, *k));
    sharing.or_else(least).map(|(k, _)| *k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| (*path).to_string()).collect()
    }

    fn leaf(entries: usize, areas: &[&str]) -> LeafLoad {
        LeafLoad {
            entries,
            areas: areas.iter().map(|area| (*area).to_string()).collect(),
        }
    }

    #[test]
    fn an_area_is_a_files_folder_at_most_a_crate_deep() {
        assert_eq!(
            area("repos/aura-harness/crates/exec/aura-exec-merge-queue/src/tree.rs"),
            "repos/aura-harness/crates/exec/aura-exec-merge-queue"
        );
        assert_eq!(
            area("repos/aura-harness/docs/a.md"),
            "repos/aura-harness/docs"
        );
        assert_eq!(area("README.md"), "");
    }

    #[test]
    fn generated_files_and_changelog_fragments_are_no_ones_area() {
        let files = strings(&[
            "repos/aura-harness/Cargo.lock",
            "repos/aura-harness/changelog.d/x.md",
            "CHANGELOG.md",
            "src/a.rs",
        ]);
        assert_eq!(areas(&files), BTreeSet::from(["src".to_string()]));
    }

    #[test]
    fn an_entry_goes_to_the_leaf_that_changes_the_same_folders() {
        let leaves = [leaf(1, &["a"]), leaf(0, &[]), leaf(2, &["b", "c"])];
        let mine = BTreeSet::from(["c".to_string()]);
        assert_eq!(choose(&mine, &leaves, 4), Some(2));
    }

    #[test]
    fn an_entry_sharing_nothing_goes_to_the_least_busy_leaf() {
        let leaves = [leaf(3, &["a"]), leaf(1, &["b"]), leaf(1, &[])];
        assert_eq!(choose(&BTreeSet::new(), &leaves, 4), Some(1));
        let other = BTreeSet::from(["z".to_string()]);
        assert_eq!(choose(&other, &leaves, 4), Some(1));
    }

    #[test]
    fn a_leaf_far_busier_than_the_rest_is_passed_over() {
        let leaves = [leaf(12, &["a"]), leaf(0, &[]), leaf(0, &[])];
        let mine = BTreeSet::from(["a".to_string()]);
        assert_eq!(choose(&mine, &leaves, 4), Some(1));
        let small = [leaf(3, &["a"]), leaf(0, &[]), leaf(0, &[])];
        assert_eq!(choose(&mine, &small, 4), Some(0), "less than a group");
    }

    #[test]
    fn no_leaf_takes_more_once_every_one_is_backlogged() {
        let full = super::super::BACKLOG;
        let leaves = [leaf(full, &["a"]), leaf(full, &[])];
        assert_eq!(choose(&BTreeSet::new(), &leaves, 4), None);
    }
}
