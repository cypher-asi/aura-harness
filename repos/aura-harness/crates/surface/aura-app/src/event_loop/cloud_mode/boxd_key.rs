//! Legacy key read for revocation only. Never used to place machines.
use aura_config::BoxdApiKey;
use std::path::Path;

/// The key in `key_file`; `None` when the file is missing or empty.
///
/// # Errors
///
/// The read error, naming the file.
pub(crate) async fn read_hub_key(key_file: &Path) -> Result<Option<BoxdApiKey>, String> {
    let raw = match tokio::fs::read_to_string(key_file).await {
        Ok(raw) => zeroize::Zeroizing::new(raw),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("reading {}: {err}", key_file.display())),
    };
    let key = raw.trim();
    Ok((!key.is_empty()).then(|| BoxdApiKey::new(key)))
}
