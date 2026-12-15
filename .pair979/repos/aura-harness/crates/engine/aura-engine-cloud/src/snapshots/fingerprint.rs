//! What decides whether a snapshot is still current: the fingerprints of
//! the base and of a project, and the build a project gets by default.
//!
//! A repo of projects keeps each in its own folder under `repos/`, each
//! with its own lockfile and nothing to build at the top
//! (`docs/monorepo.md`). Its lockfiles there count too, and its default
//! build builds each of its Cargo workspaces. A repo without `repos/` gets
//! exactly the fingerprint and build it always had.
//!
//! What a snapshot builds from is read at its build commit: the lockfiles,
//! the sub-projects under `repos/` and the default build. A folder only
//! the working tree has, or a checkout on another branch, changes nothing.

use std::path::Path;

use aura_config::MachineSize;

use super::why::{self, Key, KeyParts};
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

/// [`base_fingerprint`] with what it is made of.
pub(super) fn base_key_of(size: MachineSize, aura_version: &str) -> Key {
    let parts = KeyParts::from([
        (why::BOOTSTRAP.to_string(), BOOTSTRAP_VERSION.to_string()),
        (why::AURA.to_string(), aura_version.to_string()),
        (why::SIZE.to_string(), size.as_spec()),
    ]);
    Key {
        fingerprint: base_fingerprint(size, aura_version),
        parts,
    }
}

/// Fingerprint of a project snapshot. Reads the lockfiles of the working
/// tree (blocking).
#[must_use]
pub fn project_fingerprint(project: &Path, base: &str, build_command: &str) -> String {
    let files = in_each_folder(&sub_projects(project), FINGERPRINT_FILES);
    fingerprint_with(&files, base, build_command, |file| {
        std::fs::read(project.join(file)).ok()
    })
    .fingerprint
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
    project_key_at(project, commit, base, build_command).fingerprint
}

/// [`project_fingerprint_at`] with what it is made of (blocking).
pub(super) fn project_key_at(project: &Path, commit: &str, base: &str, build_command: &str) -> Key {
    let files = in_each_folder(&sub_projects_at(project, commit), FINGERPRINT_FILES);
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

/// The folders of the projects under `project`'s `repos/` at `commit`,
/// sorted (blocking).
fn sub_projects_at(project: &Path, commit: &str) -> Vec<String> {
    crate::delta::dirs_at(project, commit, "repos")
}

/// `project`'s toolchain files: the top's, then each sub-project's.
pub(super) fn toolchain_files(project: &Path) -> Vec<String> {
    in_each_folder(&sub_projects(project), TOOLCHAIN_FILES)
}

/// `names` at the top, then in each of `folders`.
fn in_each_folder(folders: &[String], names: &[&str]) -> Vec<String> {
    let mut files: Vec<String> = names.iter().map(|f| (*f).to_string()).collect();
    for folder in folders {
        files.extend(names.iter().map(|file| format!("{folder}/{file}")));
    }
    files
}

/// The fingerprint of `base`, `build_command` and the lockfiles `read`
/// gives, with what it is made of. The parts only describe the hash; it
/// is the one snapshots were always keyed by.
fn fingerprint_with(
    files: &[String],
    base: &str,
    build_command: &str,
    read: impl Fn(&str) -> Option<Vec<u8>>,
) -> Key {
    let mut parts = KeyParts::from([
        (why::BASE.to_string(), base.to_string()),
        (why::BUILD.to_string(), build_command.to_string()),
        (
            why::FORMAT.to_string(),
            crate::workspace::FORMAT.to_string(),
        ),
        (why::PROJECTS.to_string(), why::folders_of(files)),
    ]);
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
                parts.insert(why::file_part(file), why::short_hash(&bytes));
            }
            None => {
                hasher.update(&[0]);
            }
        }
    }
    Key {
        fingerprint: hasher.finalize().to_hex()[..16].to_string(),
        parts,
    }
}

/// The build a project gets when none is configured. A repo of projects
/// under `repos/`, with no Cargo workspace at its top, builds each of its
/// Cargo workspaces in its own folder.
#[must_use]
pub fn default_build_command(project: &Path) -> String {
    let workspaces = build_folders(project);
    if !workspaces.is_empty() {
        return cargo_in_each(&workspaces);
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

/// [`default_build_command`] of `project` at `commit`, what its snapshot
/// builds from (blocking).
#[must_use]
pub fn default_build_command_at(project: &Path, commit: &str) -> String {
    match cargo_at(project, commit) {
        Some(CargoAt::Each(workspaces)) => return cargo_in_each(&workspaces),
        Some(CargoAt::Top) => return "cargo fetch && cargo test --workspace --no-run".into(),
        None => {}
    }
    let has = |file: &str| crate::delta::file_at(project, commit, file).is_some();
    if has("package-lock.json") {
        "npm ci".into()
    } else if has("package.json") {
        "npm install".into()
    } else {
        "true".into()
    }
}

/// What a light snapshot of `project` at `commit` runs instead of its
/// default build: `cargo fetch` where that build runs cargo, which also
/// installs the pinned toolchain. `None` when the default build is no
/// Cargo build (blocking).
pub(super) fn fetch_command_at(project: &Path, commit: &str) -> Option<String> {
    Some(match cargo_at(project, commit)? {
        CargoAt::Top => "cargo fetch".into(),
        CargoAt::Each(workspaces) => workspaces
            .iter()
            .map(|folder| format!("(cd {folder} && cargo fetch)"))
            .collect::<Vec<_>>()
            .join(" && "),
    })
}

/// Where the default build runs cargo.
enum CargoAt {
    /// In the Cargo workspace at the top.
    Top,
    /// In each of these folders' Cargo workspaces, a repo of projects
    /// with none at its top.
    Each(Vec<String>),
}

/// Where the default build of `project` at `commit` runs cargo; `None`
/// when it has no Cargo workspace there (blocking).
fn cargo_at(project: &Path, commit: &str) -> Option<CargoAt> {
    let has = |file: &str| crate::delta::file_at(project, commit, file).is_some();
    if has("Cargo.toml") {
        return Some(CargoAt::Top);
    }
    let workspaces: Vec<String> = sub_projects_at(project, commit)
        .into_iter()
        .filter(|folder| has(&format!("{folder}/Cargo.toml")))
        .collect();
    (!workspaces.is_empty()).then_some(CargoAt::Each(workspaces))
}

/// The default build of a repo of projects whose Cargo workspaces are in
/// `folders`: each built in turn in its own folder.
fn cargo_in_each(folders: &[String]) -> String {
    folders
        .iter()
        .map(|folder| format!("(cd {folder} && cargo fetch && cargo test --workspace --no-run)"))
        .collect::<Vec<_>>()
        .join(" && ")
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
