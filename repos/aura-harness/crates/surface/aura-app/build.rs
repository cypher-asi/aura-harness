//! Embeds the example coding tasks the BENCH tab offers: every task of
//! `evals/coding`, `evals/gate_cost`, `evals/gate_hard`, `evals/polyglot`,
//! `evals/codebases` and `evals/swe_bench_pro_hard`, as
//! `$OUT_DIR/bench_pack.rs` (see `src/bench_pack.rs`). Also stamps the
//! build with its commit ([`stamp_commit`]).

// Build script: a panic is how it reports failure, so it may unwrap/expect.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Suites in the order the BENCH tab offers their tasks: easiest first.
const SUITES: [&str; 6] = [
    "coding",
    "gate_cost",
    "gate_hard",
    "polyglot",
    "codebases",
    "swe_bench_pro_hard",
];

fn files(dir: &Path) -> Vec<(String, PathBuf)> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out: Vec<(String, PathBuf)> = walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_entry(|e| e.file_name() != "target")
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            let relative = e
                .path()
                .strip_prefix(dir)
                .expect("walked inside dir")
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            (relative, e.path().to_path_buf())
        })
        .collect();
    out.sort();
    out
}

fn list(out: &mut String, files: &[(String, PathBuf)]) {
    out.push_str("&[");
    for (relative, path) in files {
        let _ = write!(
            out,
            "({relative:?}, include_bytes!({:?})),",
            path.display().to_string()
        );
    }
    out.push(']');
}

/// `git` run with `args` here, its output trimmed; `None` when it fails.
///
/// Read-only, and the only way this script runs git: a declared §1
/// exception (`docs/invariants.md`). `scripts/check_invariants.sh` pins
/// every call to the three reads [`stamp_commit`] makes, so a new one
/// needs its row and the script's pattern changed too.
fn git(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Stamp the build with the commit it is built from, as `AURA_GIT_SHA`
/// (boot records name it), unless the environment sets it; built again
/// when HEAD moves. Paths that don't exist aren't watched: cargo would
/// rerun the script on every build.
fn stamp_commit() {
    println!("cargo:rerun-if-env-changed=AURA_GIT_SHA");
    if std::env::var_os("AURA_GIT_SHA").is_some() {
        return;
    }
    let Some(sha) = git(&["rev-parse", "--short=12", "HEAD"]) else {
        return;
    };
    println!("cargo:rustc-env=AURA_GIT_SHA={sha}");
    let head = git(&["symbolic-ref", "-q", "HEAD"]);
    for watched in ["HEAD", "packed-refs"].into_iter().chain(head.as_deref()) {
        if let Some(path) = git(&["rev-parse", "--git-path", watched]) {
            if Path::new(&path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
}

fn main() {
    stamp_commit();
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let evals = manifest.join("../../../evals");
    println!("cargo:rerun-if-changed={}", evals.display());
    let mut out = String::from("&[\n");
    for suite in SUITES {
        let root = evals.join(suite);
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut tasks: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|dir| dir.join("task.toml").is_file())
            .collect();
        tasks.sort();
        for dir in tasks {
            let slug = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let _ = write!(
                out,
                "PackEntry {{ suite: {suite:?}, slug: {slug:?}, toml: include_str!({:?}), workspace: ",
                dir.join("task.toml").display().to_string()
            );
            list(&mut out, &files(&dir.join("workspace")));
            out.push_str(", checks: ");
            list(&mut out, &files(&dir.join("checks")));
            out.push_str(" },\n");
        }
    }
    out.push(']');
    let target =
        PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo")).join("bench_pack.rs");
    std::fs::write(target, out).expect("writing bench_pack.rs");
}
