//! The kit builds on zui alone.

#[test]
fn the_kit_depends_only_on_zui() {
    let manifest = include_str!("../../Cargo.toml");
    let deps: Vec<&str> = manifest
        .split("[dependencies]")
        .nth(1)
        .unwrap_or("")
        .lines()
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(deps, ["zui = { path = \"../zui\" }"]);
}
