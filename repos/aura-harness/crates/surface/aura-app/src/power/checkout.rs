//! Whether the app runs from an aura source checkout, and how it was
//! built there.
//!
//! The app counts as running from a checkout when its executable sits in
//! a Cargo target directory (`<target>/<profile>/aura`, the directory
//! holding Cargo's `CACHEDIR.TAG`) and an aura source tree is found
//! above the executable, or at `AURA_SOURCE_DIR`, or at
//! `CARGO_MANIFEST_DIR` (which `cargo run` sets). An installed binary is
//! in no target directory, so it never checks a build.

use std::path::{Path, PathBuf};

/// The Cargo profile a binary was built in, from the name of the target
/// directory's folder it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Profile {
    /// `target/debug`
    Dev,
    /// `target/release`
    Release,
    /// `target/<name>`, a custom profile
    Named(String),
}

impl Profile {
    /// The profile whose binaries go in the folder named `folder`.
    #[must_use]
    pub fn of_folder(folder: &str) -> Self {
        match folder {
            "debug" => Self::Dev,
            "release" => Self::Release,
            other => Self::Named(other.to_string()),
        }
    }

    /// What `cargo build` is given to build in this profile.
    #[must_use]
    pub fn cargo_args(&self) -> Vec<String> {
        match self {
            Self::Dev => Vec::new(),
            Self::Release => vec!["--release".to_string()],
            Self::Named(name) => vec!["--profile".to_string(), name.clone()],
        }
    }
}

/// An aura source checkout the running binary was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCheckout {
    /// The folder of aura's `Cargo.toml`
    pub root: PathBuf,
    /// The Cargo target directory the binary is in
    pub target_dir: PathBuf,
    /// The profile it was built in
    pub profile: Profile,
}

impl SourceCheckout {
    /// The checkout the running app was built from, if any.
    #[must_use]
    pub fn current() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let named = std::env::var_os("AURA_SOURCE_DIR")
            .or_else(|| std::env::var_os("CARGO_MANIFEST_DIR"))
            .map(PathBuf::from);
        Self::find(&super::relaunch::undeleted(exe), named.as_deref())
    }

    /// The checkout the binary `exe` was built from: an aura source tree
    /// above it, else `named` when that is one. `None` when `exe` is in
    /// no Cargo target directory.
    #[must_use]
    pub fn find(exe: &Path, named: Option<&Path>) -> Option<Self> {
        let profile_dir = exe.parent()?;
        let target_dir = profile_dir.parent()?;
        if !target_dir.join("CACHEDIR.TAG").is_file() {
            return None;
        }
        let profile = Profile::of_folder(profile_dir.file_name()?.to_str()?);
        let root = exe
            .ancestors()
            .skip(1)
            .find(|dir| is_aura_root(dir))
            .or_else(|| named.filter(|dir| is_aura_root(dir)))?;
        Some(Self {
            root: root.to_path_buf(),
            target_dir: target_dir.to_path_buf(),
            profile,
        })
    }
}

/// Whether `dir` holds the `Cargo.toml` of the `aura` package.
fn is_aura_root(dir: &Path) -> bool {
    let Ok(manifest) = std::fs::read_to_string(dir.join("Cargo.toml")) else {
        return false;
    };
    let Ok(parsed) = manifest.parse::<toml::Table>() else {
        return false;
    };
    parsed
        .get("package")
        .and_then(|package| package.get("name"))
        .and_then(toml::Value::as_str)
        == Some("aura")
}

#[cfg(test)]
mod tests {
    use super::*;

    const AURA: &str = "[package]\nname = \"aura\"\nversion = \"0.1.0\"\n";
    const OTHER: &str = "[package]\nname = \"other\"\nversion = \"0.1.0\"\n";

    /// `<root>/Cargo.toml` reading `manifest`, and an executable in
    /// `<target>/<folder>/aura`; returns the executable.
    fn tree(root: &Path, manifest: &str, target: &Path, folder: &str) -> PathBuf {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(root.join("Cargo.toml"), manifest).unwrap();
        let bin = target.join(folder);
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(target.join("CACHEDIR.TAG"), "Signature").unwrap();
        let exe = bin.join("aura");
        std::fs::write(&exe, "").unwrap();
        exe
    }

    #[test]
    fn a_binary_in_the_checkouts_target_is_found_with_its_profile() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("aura");
        for (folder, profile) in [
            ("debug", Profile::Dev),
            ("release", Profile::Release),
            ("fast", Profile::Named("fast".into())),
        ] {
            let exe = tree(&root, AURA, &root.join("target"), folder);
            let found = SourceCheckout::find(&exe, None).expect("a checkout");
            assert_eq!(found.root, root);
            assert_eq!(found.target_dir, root.join("target"));
            assert_eq!(found.profile, profile);
        }
    }

    #[test]
    fn a_target_elsewhere_is_found_through_the_named_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("src");
        let exe = tree(&root, AURA, &dir.path().join("shared"), "debug");
        assert_eq!(SourceCheckout::find(&exe, None), None);
        let found = SourceCheckout::find(&exe, Some(&root)).expect("a checkout");
        assert_eq!(found.root, root);
    }

    #[test]
    fn other_packages_and_installed_binaries_are_no_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("other");
        let exe = tree(&root, OTHER, &root.join("target"), "debug");
        assert_eq!(SourceCheckout::find(&exe, Some(&root)), None);

        let installed = dir.path().join("bin");
        std::fs::create_dir_all(&installed).unwrap();
        let aura = dir.path().join("aura-src");
        std::fs::create_dir_all(&aura).unwrap();
        std::fs::write(aura.join("Cargo.toml"), AURA).unwrap();
        let exe = installed.join("aura");
        assert_eq!(SourceCheckout::find(&exe, Some(&aura)), None);
    }

    #[test]
    fn each_profile_builds_with_its_flag() {
        assert!(Profile::Dev.cargo_args().is_empty());
        assert_eq!(Profile::Release.cargo_args(), ["--release"]);
        assert_eq!(
            Profile::Named("fast".into()).cargo_args(),
            ["--profile", "fast"]
        );
    }
}
