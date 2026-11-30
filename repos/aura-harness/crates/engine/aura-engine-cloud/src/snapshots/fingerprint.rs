//! What decides whether a snapshot is still current: the fingerprints of
//! the base and of a project, and the build a project gets by default.
//!
//! A repo of projects keeps each in its own folder under `repos/`, each
//! with its own lockfile and nothing to build at the top
//! (`docs/monorepo.md`). Its lockfiles there count too, and its default
//! build builds each of its Cargo workspaces. A repo without `repos/` gets
//! exactly the fingerprint and build it always had.

use std::path::Path;

use aura_config::MachineSize;

use super::BOOTSTRAP_VERSION;

/// Files whose contents decide a project snapshot.
const FINGERPRINT_FILES: &[&str] = &[
    "rust-toolchain.toml",
    "rust-toolchain",
    "Cargo.lock",
    "package-lock.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lockb",
    "go.sum",
    "uv.lock",
    "poetry.lock",
    "requirements.txt",
];

/// Of [`FINGERPRINT_FILES`], those naming the toolchain: a build's output
/// is only worth building on while they hold.
const TOOLCHAIN_FILES: &[&str] = &["rust-toolchain.toml", "rust-toolchain"];

/// Fingerprint of the base snapshot.
#[must_use]
pub fn base_fingerprint(size: MachineSize, aura_version: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    for part in [BOOTSTRAP_VERSION, aura_version, &size.as_spec()] {
        hasher.update(part.as_bytes());
        hasher.update(&[0]);
    }
    hasher.finalize().to_hex()[..16].to_string()
}

/// Fingerprint of a project snapshot. Reads the lockfiles of the working
/// tree (blocking).
#[must_use]
pub fn project_fingerprint(project: &Path, base: &str, build_command: &str) -> String {
    let files = fingerprint_files(project);
    fingerprint_with(&files, base, build_command, |file| {
        std::fs::read(project.join(file)).ok()
    })
}

/// [`project_fingerprint`] of the lockfiles at `commit`, the one the
/// snapshot is built from (blocking).
#[must_use]
pub fn project_fingerprint_at(
    project: &Path,
    commit: &str,
    base: &str,
    build_command: &str,
) -> String {
    let files = fingerprint_files(project);
    fingerprint_with(&files, base, build_command, |file| {
        crate::delta::file_at(project, commit, file)
    })
}

/// The folders of the projects under `project`'s `repos/`, sorted: `repos/
/// aura-harness` and the like; none for a repo of one project.
fn sub_projects(project: &Path) -> Vec<String> {
    let Ok(listed) = std::fs::read_dir(project.join("repos")) else {
        return Vec::new();
    };
    let mut found: Vec<String> = listed
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .map(|name| format!("repos/{name}"))
        .collect();
    found.sort();
    found
}

/// The files whose contents decide `project`'s snapshot: the top's, then
/// each sub-project's lockfiles.
fn fingerprint_files(project: &Path) -> Vec<String> {
    in_each_folder(project, FINGERPRINT_FILES)
}

/// `project`'s toolchain files: the top's, then each sub-project's.
pub(super) fn toolchain_files(project: &Path) -> Vec<String> {
    in_each_folder(project, TOOLCHAIN_FILES)
}

/// `names` at `project`'s top, then in each of its sub-projects.
fn in_each_folder(project: &Path, names: &[&str]) -> Vec<String> {
    let mut files: Vec<String> = names.iter().map(|f| (*f).to_string()).collect();
    for folder in sub_projects(project) {
        files.extend(names.iter().map(|file| format!("{folder}/{file}")));
    }
    files
}

/// The fingerprint of `base`, `build_command` and the lockfiles `read`
/// gives.
fn fingerprint_with(
    files: &[String],
    base: &str,
    build_command: &str,
    read: impl Fn(&str) -> Option<Vec<u8>>,
) -> String {
    let mut hasher = blake3::Hasher::new();
    for part in [base, build_command, crate::workspace::FORMAT] {
        hasher.update(part.as_bytes());
        hasher.update(&[0]);
    }
    for file in files {
        hasher.update(file.as_bytes());
        match read(file) {
            Some(bytes) => {
                hasher.update(&[1]);
                hasher.update(&bytes);
            }
            None => {
                hasher.update(&[0]);
            }
        }
    }
    hasher.finalize().to_hex()[..16].to_string()
}

/// The build a project gets when none is configured. A repo of projects
/// under `repos/`, with no Cargo workspace at its top, builds each of its
/// Cargo workspaces in its own folder.
#[must_use]
pub fn default_build_command(project: &Path) -> String {
    let workspaces = build_folders(project);
    if !workspaces.is_empty() {
        return workspaces
            .iter()
            .map(|folder| {
                format!("(cd {folder} && cargo fetch && cargo test --workspace --no-run)")
            })
            .collect::<Vec<_>>()
            .join(" && ");
    }
    if project.join("Cargo.toml").is_file() {
        "cargo fetch && cargo test --workspace --no-run".into()
    } else if project.join("package-lock.json").is_file() {
        "npm ci".into()
    } else if project.join("package.json").is_file() {
        "npm install".into()
    } else {
        "true".into()
    }
}

/// The folders whose Cargo workspaces [`default_build_command`] builds in
/// turn: those of a repo of projects with no workspace at its top; none
/// otherwise.
pub(super) fn build_folders(project: &Path) -> Vec<String> {
    if project.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    sub_projects(project)
        .into_iter()
        .filter(|folder| project.join(folder).join("Cargo.toml").is_file())
        .collect()
}
