//! zui stands alone: no manifest of the project names an aura crate or
//! a dependency outside the project, so any project can use it.

use std::path::Path;

/// Every `Cargo.toml` of the project: the workspace's and each crate's.
fn manifests() -> Vec<(String, String)> {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = vec![top.join("Cargo.toml")];
    let crates = std::fs::read_dir(top.join("crates")).unwrap_or_else(|e| panic!("crates: {e}"));
    for entry in crates.flatten() {
        found.push(entry.path().join("Cargo.toml"));
    }
    found
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            (path.display().to_string(), text)
        })
        .collect()
}

#[test]
fn no_manifest_names_an_aura_crate() {
    for (path, text) in manifests() {
        for line in text.lines() {
            let name = line.trim_start();
            assert!(
                !name.starts_with("aura") && !name.contains("workspace-hack"),
                "{path}: `{line}`: zui depends on no aura crate"
            );
        }
    }
}

#[test]
fn every_dependency_is_a_crate_of_the_project() {
    for (path, text) in manifests() {
        let mut in_deps = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_deps = line.contains("dependencies");
                continue;
            }
            if in_deps && !line.is_empty() && !line.starts_with('#') {
                assert!(
                    line.starts_with("zui") && line.contains("path = \"../"),
                    "{path}: `{line}`: zui uses only the standard library"
                );
            }
        }
    }
}
