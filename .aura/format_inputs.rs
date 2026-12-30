//! Linux seeded preship only. Compile with rustc so a cold Cargo build isn't
//! a prerequisite for formatting. Any error means run the real gate.
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn require(ok: bool) -> io::Result<()> {
    ok.then_some(())
        .ok_or_else(|| io::Error::other("uncertain format inputs"))
}

// Only the projects' build output, not source modules named `target`.
fn output(path: &Path) -> bool {
    path.components()
        .nth(1)
        .is_some_and(|c| c.as_os_str() == "target")
}

fn covered(repos: &Path, path: &Path) -> bool {
    path.canonicalize().is_ok_and(|p| {
        p.is_file()
            && p.strip_prefix(repos)
                .is_ok_and(|relative| !output(relative))
    })
}

// A path attribute can take rustfmt outside the tree. Require evidence
// from the actual successful run, not just Cargo's list of crate roots.
fn verify_paths(repos: &Path, log: impl BufRead) -> io::Result<()> {
    let mut found = false;
    for line in log.lines() {
        let line = line?;
        if let Some(path) = line.strip_prefix("Formatting ") {
            require(covered(repos, Path::new(path)))?;
            found = true;
        } else {
            require(line.starts_with("Spent ") && line.ends_with(" in the formatting phase"))?;
        }
    }
    require(found)
}

fn file(out: &mut impl Write, path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    require(meta.is_file())?;
    writeln!(
        out,
        "{path:?} {} {} {} {} {}",
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec(),
        meta.len()
    )?;
    require(io::copy(&mut fs::File::open(path)?, out)? == meta.len())
}

fn tree(out: &mut impl Write, repos: &Path, dir: &Path) -> io::Result<()> {
    let mut paths = fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    for path in paths {
        let relative = path.strip_prefix(repos).map_err(io::Error::other)?;
        if output(relative) {
            continue;
        }
        if path.symlink_metadata()?.is_dir() {
            writeln!(out, "dir {path:?}")?;
            tree(out, repos, &path)?;
        } else {
            file(out, &path)?;
        }
    }
    Ok(())
}

fn config(out: &mut impl Write, root: &Path) -> io::Result<()> {
    let home = PathBuf::from(env::var_os("HOME").ok_or_else(|| io::Error::other("no home"))?);
    let config = env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let cargo = env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    for dir in root
        .ancestors()
        .chain([home.as_path(), &config.join("rustfmt"), &cargo])
    {
        for name in [
            "rustfmt.toml",
            ".rustfmt.toml",
            "rust-toolchain",
            "rust-toolchain.toml",
            ".cargo/config",
            ".cargo/config.toml",
            "config",
            "config.toml",
        ] {
            let path = dir.join(name);
            if path.try_exists()? {
                file(out, &path)?;
            }
        }
    }
    Ok(())
}

fn tools(out: &mut impl Write) -> io::Result<()> {
    require(env::var_os("RUSTFMT").is_none())?;
    let path = env::var_os("PATH").ok_or_else(|| io::Error::other("no PATH"))?;
    for name in ["cargo", "cargo-fmt", "rustfmt", "rustc"] {
        let proxy = env::split_paths(&path)
            .map(|p| p.join(name))
            .find(|p| p.is_file())
            .ok_or_else(|| io::Error::other("missing tool"))?;
        let resolved = Command::new("rustup").args(["which", name]).output()?;
        require(resolved.status.success())?;
        let tool = Path::new(
            std::str::from_utf8(&resolved.stdout)
                .map_err(io::Error::other)?
                .trim(),
        );
        for binary in [proxy.canonicalize()?, tool.canonicalize()?] {
            let meta = binary.metadata()?;
            writeln!(
                out,
                "{binary:?} {} {} {} {}",
                meta.dev(),
                meta.ino(),
                meta.ctime(),
                meta.ctime_nsec()
            )?;
        }
    }
    Ok(())
}

fn snapshot(out: &mut impl Write, root: &Path, repos: &Path) -> io::Result<()> {
    // Bash sets `_` to the freshly compiled helper's random path.
    let mut vars = env::vars_os().filter(|(k, _)| k != "_").collect::<Vec<_>>();
    vars.sort();
    writeln!(out, "{vars:?}")?;
    for args in [["rev-parse", "HEAD"], ["rev-parse", "refs/aura/hub-head"]] {
        let result = Command::new("git").args(args).output()?;
        require(result.status.success())?;
        out.write_all(&result.stdout)?;
    }
    tools(out)?;
    // Re-evaluate Cargo's actual selection (including editions and path
    // dependencies), without running rustfmt. New roots, even from a glob
    // outside the workspace, must force a real check.
    let roots = Command::new("cargo")
        .args(["fmt", "--all", "--", "--check", "--color", "never"])
        .env("RUSTFMT", "/bin/echo")
        .output()?;
    require(roots.status.success() && roots.stderr.is_empty())?;
    let args = std::str::from_utf8(&roots.stdout).map_err(io::Error::other)?;
    require(!args.is_empty())?;
    for line in args.lines() {
        let (files, flags) = line
            .split_once(" --edition ")
            .ok_or_else(|| io::Error::other("unknown cargo-fmt invocation"))?;
        require(flags.ends_with(" --check --color never"))?;
        require(files.split(' ').all(|name| covered(repos, Path::new(name))))?;
    }
    out.write_all(&roots.stdout)?;
    config(out, root)?;
    file(out, &root.join(".aura/queue-check.sh"))?;
    file(out, &root.join(".aura/format_inputs.rs"))?;
    tree(out, repos, repos)
}

fn main() -> io::Result<()> {
    let root = Path::new("../..").canonicalize()?;
    let repos = root.join("repos");
    require(env::current_dir()? == repos.join("aura-harness"))?;
    if env::args().nth(1).as_deref() == Some("--verify-paths") {
        return verify_paths(&repos, io::stdin().lock());
    }
    let mut hash = Command::new("/usr/bin/sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = hash
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("no hash input"))?;
    let result = snapshot(&mut input, &root, &repos);
    drop(input);
    let digest = hash.wait_with_output()?;
    result?;
    require(digest.status.success())?;
    let text = std::str::from_utf8(&digest.stdout).map_err(io::Error::other)?;
    let hex = text
        .strip_suffix("  -\n")
        .ok_or_else(|| io::Error::other("invalid digest"))?;
    println!("{hex}");
    Ok(())
}
