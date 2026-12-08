//! Explicit hub operator provisioning. Neither session startup nor a worker
//! can import an ambient token. The operator supplies a trusted hub directory.
use super::UploadError;
use std::{io::Read, path::Path};

pub(super) const TOKEN_FILE: &str = "private-blob.token";

pub(super) fn read_token(input: impl Read) -> Result<String, &'static str> {
    let mut token = String::new();
    input
        .take(8193)
        .read_to_string(&mut token)
        .map_err(|_| "cannot read private Blob credential")?;
    if token.len() > 8192 {
        return Err("private-blob.token is too large");
    }
    Ok(token)
}

/// Install a private Blob credential once, in the existing hub data directory.
/// The caller must run as the hub account with a directory inaccessible to
/// agent shells. Never changes permissions on existing files or directories.
///
/// # Errors
/// Refuses invalid credentials, existing destinations and platforms where the
/// operator must arrange a restricted ACL instead.
pub fn provision_private_blob(data_dir: &Path, input: impl Read) -> Result<(), UploadError> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        if !data_dir.is_absolute() {
            return Err(UploadError::Blob("supply the absolute hub data directory"));
        }
        let token = read_token(input).map_err(UploadError::Blob)?;
        let token = token.trim_end_matches(['\r', '\n']);
        super::blob::Blob::store_label(token).map_err(UploadError::Blob)?;
        let path = data_dir.join(TOKEN_FILE);
        let at_path = |source| UploadError::io(&path, source);
        let mut staged = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o600))
            .tempfile_in(data_dir)
            .map_err(at_path)?;
        staged.write_all(token.as_bytes()).map_err(at_path)?;
        staged.as_file().sync_all().map_err(at_path)?;
        staged
            .persist_noclobber(&path)
            .map_err(|err| at_path(err.error))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (data_dir, input);
        Err(UploadError::Blob(
            "mount private-blob.token with a hub-account-only ACL",
        ))
    }
}
