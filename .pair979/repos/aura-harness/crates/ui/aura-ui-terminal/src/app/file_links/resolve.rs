//! What file a path written in the chat means, inside a root: the path
//! itself, the path under a project of `repos/`, or a file whose path
//! ends with it, matched on whole segments. Each finds paths relative to
//! the root, `/` between segments, so a cloud agent's machine can be
//! asked for one found in its project's folder here.

use std::path::Path;

/// The folder of a monorepo's projects, under the root.
const PROJECTS_DIR: &str = "repos";

/// What a tier of the lookup found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found {
    /// No file
    Nothing,
    /// The one file it means, relative to the root
    One(String),
    /// Every file it may mean, relative to the root, best first
    Several(Vec<String>),
}

impl Found {
    /// What `paths` found, ranked ([`rank`]).
    pub(super) fn of(paths: Vec<String>) -> Self {
        let mut paths = rank(paths);
        match paths.len() {
            0 => Self::Nothing,
            1 => Self::One(paths.remove(0)),
            _ => Self::Several(paths),
        }
    }
}

/// The segments of `path` for a match on its end: `None` for a path that
/// is absolute or has a `..`, which only ever means itself, and for one
/// with no segment. `.` segments and empty ones are dropped.
pub(super) fn link_segments(path: &str) -> Option<Vec<String>> {
    if path.starts_with('/') || Path::new(path).is_absolute() {
        return None;
    }
    let mut segments = Vec::new();
    for segment in path.split(['/', '\\']) {
        match segment {
            "" | "." => {}
            ".." => return None,
            other => segments.push(other.to_string()),
        }
    }
    (!segments.is_empty()).then_some(segments)
}

/// The first two tiers, which ask the disk only a few times: `path` is a
/// file under `root`, as written; else it is one under a project of
/// `root`'s `repos/`. A path [`link_segments`] refuses gets the first
/// only.
pub(super) fn quick(root: &Path, path: &str) -> Found {
    if root.join(path).is_file() {
        return Found::One(path.to_string());
    }
    let Some(segments) = link_segments(path) else {
        return Found::Nothing;
    };
    Found::of(in_projects(root, &segments.join("/")))
}

/// `relative` under each project folder of `root`'s `repos/` that holds
/// it as a file, as paths relative to `root`.
fn in_projects(root: &Path, relative: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join(PROJECTS_DIR)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .map(|project| format!("{PROJECTS_DIR}/{project}/{relative}"))
        .filter(|found| root.join(found).is_file())
        .collect()
}

/// The paths of `files` that end with `segments`, whole segment by whole
/// segment: `ui/a.rs` ends `crates/ui/a.rs`, not `crates/aura-ui/a.rs`.
pub(super) fn suffix_matches(files: &[String], segments: &[String]) -> Vec<String> {
    let tail = segments.join("/");
    let after_slash = format!("/{tail}");
    files
        .iter()
        .filter(|file| **file == tail || file.ends_with(&after_slash))
        .cloned()
        .collect()
}

/// The folders `files` lie in whose paths end with `segments`, whole
/// segment by whole segment, once each: `ui/x` ends `crates/ui/x`, the
/// folder of `crates/ui/x/a.rs`.
pub(super) fn folder_matches(files: &[String], segments: &[String]) -> Vec<String> {
    let tail = segments.join("/");
    let (inner, leading) = (format!("/{tail}/"), format!("{tail}/"));
    let mut folders = Vec::new();
    for file in files {
        if file.starts_with(&leading) {
            folders.push(tail.clone());
        }
        let ends = file
            .match_indices(&inner)
            .map(|(at, _)| at + inner.len() - 1);
        folders.extend(ends.map(|end| file[..end].to_string()));
    }
    rank(folders)
}

/// `paths` best first, once each: the fewest segments, as the nearest
/// the root is likeliest meant, then by name.
pub(super) fn rank(mut paths: Vec<String>) -> Vec<String> {
    paths.sort_by(|a, b| {
        let depth = |path: &str| path.matches('/').count();
        depth(a).cmp(&depth(b)).then_with(|| a.cmp(b))
    });
    paths.dedup();
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(paths: &[&str]) -> Vec<String> {
        paths.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn segments_drop_dots_and_refuse_climbs_and_absolute_paths() {
        let cases: [(&str, Option<&[&str]>); 7] = [
            ("src/a.rs", Some(&["src", "a.rs"])),
            ("./src//a.rs", Some(&["src", "a.rs"])),
            ("a.rs", Some(&["a.rs"])),
            ("../a.rs", None),
            ("src/../a.rs", None),
            ("/etc/passwd", None),
            ("./", None),
        ];
        for (path, want) in cases {
            assert_eq!(link_segments(path), want.map(strings), "{path}");
        }
    }

    #[test]
    fn a_suffix_matches_on_whole_segments_only() {
        let files = strings(&[
            "repos/h/crates/ui/aura-ui-terminal/src/lib.rs",
            "repos/h/crates/ui/aura-ui/src/lib.rs",
            "lib.rs",
            "src/mylib.rs",
        ]);
        let found = |path: &str| suffix_matches(&files, &link_segments(path).unwrap());
        assert_eq!(
            found("aura-ui-terminal/src/lib.rs"),
            strings(&["repos/h/crates/ui/aura-ui-terminal/src/lib.rs"])
        );
        assert!(found("ui-terminal/src/lib.rs").is_empty());
        assert!(found("i/src/lib.rs").is_empty());
        assert_eq!(found("ui/aura-ui/src/lib.rs").len(), 1);
        assert_eq!(
            found("lib.rs"),
            strings(&[
                "repos/h/crates/ui/aura-ui-terminal/src/lib.rs",
                "repos/h/crates/ui/aura-ui/src/lib.rs",
                "lib.rs",
            ])
        );
    }

    #[test]
    fn a_folder_matches_on_whole_segments_wherever_files_lie_in_it() {
        let files = strings(&[
            "repos/h/crates/ui/x/src/a.rs",
            "repos/h/crates/ui/x/b.rs",
            "ui/x/c.rs",
            "repos/h/crates/aura-ui/x/d.rs",
        ]);
        let found = |path: &str| folder_matches(&files, &link_segments(path).unwrap());
        assert_eq!(found("ui/x"), strings(&["ui/x", "repos/h/crates/ui/x"]));
        assert!(found("i/x").is_empty());
        assert!(found("x/c.rs").is_empty(), "a file is no folder");
    }

    #[test]
    fn the_shallowest_path_ranks_first_then_by_name_once_each() {
        let ranked = rank(strings(&["a/b/c.rs", "z.rs", "b/c.rs", "a/c.rs", "z.rs"]));
        assert_eq!(ranked, strings(&["z.rs", "a/c.rs", "b/c.rs", "a/b/c.rs"]));
        assert_eq!(Found::of(Vec::new()), Found::Nothing);
        assert_eq!(Found::of(strings(&["x"])), Found::One("x".into()));
    }

    #[test]
    fn the_quick_tiers_find_the_path_itself_then_under_each_project() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for file in [
            "src/a.rs",
            "repos/p/src/b.rs",
            "repos/q/src/b.rs",
            "repos/p/c.rs",
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        assert_eq!(quick(root, "src/a.rs"), Found::One("src/a.rs".into()));
        assert_eq!(quick(root, "./c.rs"), Found::One("repos/p/c.rs".into()));
        assert_eq!(
            quick(root, "src/b.rs"),
            Found::Several(strings(&["repos/p/src/b.rs", "repos/q/src/b.rs"]))
        );
        assert_eq!(quick(root, "src"), Found::Nothing, "a folder is no file");
        assert_eq!(quick(root, "../c.rs"), Found::Nothing);
        assert_eq!(quick(root, "gone.rs"), Found::Nothing);
    }
}
