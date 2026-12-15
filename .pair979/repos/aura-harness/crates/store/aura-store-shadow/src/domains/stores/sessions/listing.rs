//! Which files under `<data_dir>/sessions` are rows, and their keys:
//! `<agent hex>/<started_ms>.json` and `<agent hex>/current` in
//! [`SESSION_CHECKPOINTS`], `<agent hex>/notes.jsonl` in [`CHAT_NOTES`].
//! Anything else (a checkpoint's temporary file, a folder not named by an
//! agent id) is no row.

use super::{CHAT_NOTES, SESSION_CHECKPOINTS};
use aura_core_types::AgentId;
use aura_db::Table;
use std::io::ErrorKind;
use std::path::Path;

/// The sessions folder in the data directory.
pub const SESSIONS: &str = "sessions";

/// The pointer to an agent's session in use (`aura-agent`'s checkpoints).
const CURRENT: &str = "current";

/// An agent's chat notes (`aura-app`'s `chat_notes`).
const NOTES: &str = "notes.jsonl";

/// One file that is a row: its table and key, and its path from the data
/// directory.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub table: Table,
    pub key: String,
    pub rel: String,
}

/// The row a file `name` in agent `agent`'s folder is, if any.
fn row_of(agent: &str, name: &str) -> Option<(Table, String)> {
    if name == NOTES {
        return Some((CHAT_NOTES, agent.to_string()));
    }
    if name == CURRENT {
        return Some((SESSION_CHECKPOINTS, format!("{agent}/{CURRENT}")));
    }
    let started = name.strip_suffix(".json")?;
    let ms: u64 = started.parse().ok()?;
    // `007.json` would read as session 7, which is another file.
    (ms.to_string() == started).then(|| (SESSION_CHECKPOINTS, format!("{agent}/{started}")))
}

/// The path from the data directory of the file row `key` of `table`
/// stands for: [`row_of`] backwards.
#[must_use]
pub fn rel_path(table: Table, key: &str) -> Option<String> {
    match table {
        CHAT_NOTES => is_agent(key).then(|| format!("{SESSIONS}/{key}/{NOTES}")),
        SESSION_CHECKPOINTS => {
            let (agent, name) = key.split_once('/')?;
            if !is_agent(agent) {
                return None;
            }
            let file = if name == CURRENT {
                CURRENT.to_string()
            } else {
                format!("{name}.json")
            };
            (row_of(agent, &file).as_ref().map(|(_, k)| k.as_str()) == Some(key))
                .then(|| format!("{SESSIONS}/{agent}/{file}"))
        }
        _ => None,
    }
}

/// Whether `name` is an agent id as its folder is named.
fn is_agent(name: &str) -> bool {
    AgentId::from_hex(name).is_ok_and(|id| id.to_hex() == name)
}

/// Every file under `data_dir/sessions` that is a row, in table and key
/// order. A folder that goes while it is listed is skipped.
///
/// # Errors
/// The I/O error listing a folder.
pub fn list(data_dir: &Path) -> std::io::Result<Vec<Found>> {
    let root = data_dir.join(SESSIONS);
    let mut found = Vec::new();
    let Some(agents) = read_dir(&root)? else {
        return Ok(found);
    };
    for agent in agents {
        let agent = agent?;
        let Some(name) = agent.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !is_agent(&name) || !agent.file_type()?.is_dir() {
            continue;
        }
        let Some(files) = read_dir(&agent.path())? else {
            continue;
        };
        for file in files {
            let file = file?;
            if !file.file_type()?.is_file() {
                continue;
            }
            let Some(file_name) = file.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if let Some((table, key)) = row_of(&name, &file_name) {
                let rel = format!("{SESSIONS}/{name}/{file_name}");
                found.push(Found { table, key, rel });
            }
        }
    }
    found.sort();
    Ok(found)
}

/// A folder's entries, or `None` when it isn't there.
fn read_dir(dir: &Path) -> std::io::Result<Option<std::fs::ReadDir>> {
    match std::fs::read_dir(dir) {
        Ok(entries) => Ok(Some(entries)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
