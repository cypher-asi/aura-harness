//! zui stands alone: its manifest names no aura crate and no dependency
//! at all, so any project can use it.

/// The project's one manifest.
const MANIFEST: &str = include_str!("../../Cargo.toml");

#[test]
fn the_manifest_names_no_aura_crate() {
    for line in MANIFEST.lines() {
        let name = line.trim_start();
        assert!(
            !name.starts_with("aura") && !name.contains("workspace-hack"),
            "`{line}`: zui depends on no aura crate"
        );
    }
}

#[test]
fn zui_uses_only_the_standard_library() {
    let tables: Vec<&str> = MANIFEST
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with('[') && line.contains("dependencies"))
        .collect();
    assert!(tables.is_empty(), "zui takes no dependency: {tables:?}");
}
