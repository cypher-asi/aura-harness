//! Where a transfer reads and writes: only inside the calling agent's
//! workspace, checked as the file tools check paths
//! ([`crate::Sandbox`]): normalized, symlinks resolved, and the result
//! under the root.

use super::super::RenderError;
use crate::{Sandbox, ToolError};
use std::path::{Path, PathBuf};

/// The folder under the workspace downloads go in.
pub const RENDERS_DIR: &str = "renders";

/// `path`, an existing file under `workspace`, resolved.
///
/// # Errors
/// [`RenderError::InvalidArgs`] when it escapes the workspace (through
/// `..` or a symlink), doesn't exist, or isn't a file.
pub fn upload_path(tool: &str, workspace: &Path, path: &str) -> Result<PathBuf, RenderError> {
    let sandbox = sandbox(tool, workspace)?;
    let resolved = sandbox
        .resolve_existing(path)
        .map_err(|error| match error {
            ToolError::SandboxViolation { .. } => {
                RenderError::invalid(tool, format!("{path} is outside the agent's workspace"))
            }
            ToolError::PathNotFound(_) => {
                RenderError::invalid(tool, format!("{path} doesn't exist"))
            }
            other => RenderError::invalid(tool, format!("{path}: {other}")),
        })?;
    if !resolved.is_file() {
        return Err(RenderError::invalid(tool, format!("{path} isn't a file")));
    }
    Ok(resolved)
}

/// `renders/<job_id>/` under `workspace`, made if missing. `job_id` is
/// a checked Render id, so it is one plain component.
///
/// # Errors
/// [`RenderError::InvalidArgs`] when the folder can't be made, or
/// resolves outside the workspace (a `renders` symlink pointing out).
pub fn renders_dir(tool: &str, workspace: &Path, job_id: &str) -> Result<PathBuf, RenderError> {
    let sandbox = sandbox(tool, workspace)?;
    let outside = || RenderError::invalid(tool, "the renders folder is outside the workspace");
    let cant_make = |what: &str, error: std::io::Error| {
        RenderError::invalid(tool, format!("can't make {what}: {error}"))
    };
    // Each level is checked before anything is made inside it, so a
    // symlink pointing out never gets a folder made at its far end.
    let renders = sandbox.root().join(RENDERS_DIR);
    if !renders.exists() {
        std::fs::create_dir(&renders).map_err(|e| cant_make(RENDERS_DIR, e))?;
    }
    let renders = sandbox
        .resolve_existing(RENDERS_DIR)
        .map_err(|_| outside())?;
    let job_dir = renders.join(job_id);
    if !job_dir.exists() {
        std::fs::create_dir(&job_dir)
            .map_err(|e| cant_make(&format!("{RENDERS_DIR}/{job_id}"), e))?;
    }
    sandbox.resolve_existing(&job_dir).map_err(|_| outside())
}

fn sandbox(tool: &str, workspace: &Path) -> Result<Sandbox, RenderError> {
    if !workspace.is_dir() {
        return Err(RenderError::invalid(
            tool,
            format!(
                "the agent's workspace {} doesn't exist",
                workspace.display()
            ),
        ));
    }
    Sandbox::new(workspace)
        .map_err(|error| RenderError::invalid(tool, format!("the agent's workspace: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_must_be_a_file_inside_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("ws");
        std::fs::create_dir_all(workspace.join("scenes")).unwrap();
        std::fs::write(workspace.join("scenes/shot.zip"), b"zip").unwrap();
        std::fs::write(dir.path().join("secret.zip"), b"zip").unwrap();

        assert!(upload_path("t", &workspace, "scenes/shot.zip").is_ok());
        for (path, why) in [
            ("../secret.zip", "outside"),
            ("scenes/none.zip", "doesn't exist"),
            ("scenes", "isn't a file"),
        ] {
            let error = upload_path("t", &workspace, path).unwrap_err().to_string();
            assert!(error.contains(why), "{path}: {error}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_workspace_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("ws");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(dir.path().join("secret.zip"), b"zip").unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret.zip"), workspace.join("link.zip"))
            .unwrap();
        let error = upload_path("t", &workspace, "link.zip").unwrap_err();
        assert!(error.to_string().contains("outside"), "{error}");

        std::os::unix::fs::symlink(dir.path(), workspace.join(RENDERS_DIR)).unwrap();
        assert!(renders_dir("t", &workspace, "job-1").is_err());
        assert!(!dir.path().join("job-1").exists(), "nothing made outside");
    }

    #[test]
    fn downloads_go_in_renders_job() {
        let dir = tempfile::tempdir().unwrap();
        let made = renders_dir("t", dir.path(), "job-1").unwrap();
        assert!(made.is_dir() && made.ends_with("renders/job-1"));
    }
}
