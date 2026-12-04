//! Which lane a push lands on: the leaf lane whose paths most of its
//! files are under, among those with room; else a lane with no paths;
//! else the least loaded.
//!
//! ## Invariants
//!
//! - Only leaves take pushes ([`Topology::leaves`]); a lane with children
//!   takes only their tips.
//! - A lane with as many entries waiting as its backlog takes a push only
//!   when every leaf is as full, so one busy area never stops the rest.
//! - Ties go to the lane with fewer waiting, then to the file's order:
//!   the same files and loads always pick the same lane.

use super::topology::{Lane, Topology};
use std::collections::HashMap;

/// The lane a push changing `files` goes to, given each lane's entries
/// waiting by name (a lane missing has none).
#[must_use]
pub fn pick<'t>(
    topology: &'t Topology,
    files: &[String],
    waiting: &HashMap<String, usize>,
) -> &'t Lane {
    let load = |lane: &Lane| waiting.get(&lane.name).copied().unwrap_or(0);
    let has_room = |lane: &Lane| load(lane) < lane.backlog();
    let fewest = |lanes: Vec<&'t Lane>| lanes.into_iter().min_by_key(|lane| load(lane));
    let leaves: Vec<&Lane> = topology.leaves().collect();
    let scored: Vec<(usize, &Lane)> = leaves
        .iter()
        .filter(|lane| has_room(lane))
        .map(|lane| (matches(lane, files), *lane))
        .collect();
    if let Some(best) = scored
        .iter()
        .map(|(score, _)| *score)
        .max()
        .filter(|&s| s > 0)
    {
        let top = scored
            .iter()
            .filter(|(score, _)| *score == best)
            .map(|(_, lane)| *lane);
        if let Some(lane) = fewest(top.collect()) {
            return lane;
        }
    }
    let open = |lane: &&Lane| has_room(lane);
    let general: Vec<&Lane> = leaves
        .iter()
        .copied()
        .filter(|l| l.paths.is_empty())
        .collect();
    fewest(general.iter().copied().filter(open).collect())
        .or_else(|| fewest(leaves.iter().copied().filter(open).collect()))
        .or_else(|| fewest(leaves.clone()))
        .unwrap_or_else(|| &topology.lanes()[0])
}

/// How many of `files` are under one of `lane`'s paths.
fn matches(lane: &Lane, files: &[String]) -> usize {
    files
        .iter()
        .filter(|file| {
            lane.paths
                .iter()
                .any(|path| file.starts_with(path.as_str()))
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANES: &str = r#"
[[lane]]
name = "ui"
paths = ["crates/ui/"]
backlog = 2

[[lane]]
name = "ui-2"
paths = ["crates/ui/"]
backlog = 2

[[lane]]
name = "exec"
paths = ["crates/exec/"]
backlog = 2

[[lane]]
name = "rest"
backlog = 2
"#;

    fn lanes() -> Topology {
        Topology::parse(LANES).unwrap().unwrap()
    }

    fn files(paths: &[&str]) -> Vec<String> {
        paths.iter().map(ToString::to_string).collect()
    }

    fn waiting(loads: &[(&str, usize)]) -> HashMap<String, usize> {
        loads.iter().map(|(n, w)| ((*n).to_string(), *w)).collect()
    }

    #[test]
    fn a_push_goes_to_the_lane_most_of_its_files_are_under() {
        let lanes = lanes();
        let push = files(&["crates/exec/a.rs", "crates/exec/b.rs", "crates/ui/c.rs"]);
        assert_eq!(pick(&lanes, &push, &HashMap::new()).name, "exec");
        let docs = files(&["docs/x.md"]);
        assert_eq!(pick(&lanes, &docs, &HashMap::new()).name, "rest");
    }

    #[test]
    fn lanes_of_one_area_share_its_pushes_by_load() {
        let lanes = lanes();
        let push = files(&["crates/ui/a.rs"]);
        assert_eq!(pick(&lanes, &push, &HashMap::new()).name, "ui");
        assert_eq!(pick(&lanes, &push, &waiting(&[("ui", 1)])).name, "ui-2");
    }

    #[test]
    fn a_full_lane_sends_its_pushes_elsewhere_until_all_are_full() {
        let lanes = lanes();
        let push = files(&["crates/ui/a.rs"]);
        let full_ui = waiting(&[("ui", 2), ("ui-2", 2)]);
        assert_eq!(pick(&lanes, &push, &full_ui).name, "rest");
        let all_full = waiting(&[("ui", 2), ("ui-2", 3), ("exec", 2), ("rest", 2)]);
        assert_eq!(pick(&lanes, &push, &all_full).name, "ui");
    }
}
