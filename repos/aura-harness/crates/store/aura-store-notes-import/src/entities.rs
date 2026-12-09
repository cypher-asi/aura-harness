//! `entities.sqlite3`: the fields and aliases written in textcat's
//! inspector. Mentions, backlinks and label search are rebuilt from the
//! notes, so only `entity` and `alias` are read.

use crate::error::{sqlite, ImportError};
use crate::sqlite::{columns, open_copy, pick, text};
use aura_core_notes::{EntityKey, EntityKind, EntityRecord};
use rusqlite::Connection;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// Each entity with fields or aliases, and how many rows were passed
/// over.
pub(crate) fn read(path: &Path, now_ms: u64) -> Result<(Vec<EntityRecord>, usize), ImportError> {
    let copy = open_copy(path)?;
    let aliases = aliases(&copy.conn).map_err(sqlite(path))?;
    let (mut records, skipped) = entities(&copy.conn, now_ms).map_err(sqlite(path))?;
    for (id, record) in &mut records {
        if let Some(names) = aliases.get(id) {
            record.aliases.clone_from(names);
        }
    }
    let kept = records
        .into_iter()
        .map(|(_, record)| record)
        .filter(|record| !record.fields.is_empty() || !record.aliases.is_empty())
        .collect();
    Ok((kept, skipped))
}

type Rows = (Vec<(String, EntityRecord)>, usize);

fn entities(conn: &Connection, now_ms: u64) -> Result<Rows, rusqlite::Error> {
    let have = columns(conn, "entity")?;
    let (Some(kind), Some(label)) = (pick(&have, &["kind"]), pick(&have, &["label"])) else {
        return Ok((Vec::new(), 0));
    };
    let id = pick(&have, &["id"]).unwrap_or("rowid");
    let metadata =
        pick(&have, &["metadata"]).map_or_else(|| "NULL".to_owned(), |m| format!("\"{m}\""));
    let sql = format!("SELECT \"{id}\", \"{kind}\", \"{label}\", {metadata} FROM entity");
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    let mut skipped = 0;
    while let Some(row) = rows.next()? {
        let cells = (
            text(row.get_ref(0)?),
            text(row.get_ref(1)?),
            text(row.get_ref(2)?),
        );
        let (Some(id), Some(kind), Some(label)) = cells else {
            skipped += 1;
            continue;
        };
        let Some(kind) = EntityKind::parse(&kind.to_ascii_lowercase()) else {
            skipped += 1;
            continue;
        };
        let fields = text(row.get_ref(3)?)
            .map(|m| fields(&m))
            .unwrap_or_default();
        out.push((
            id,
            EntityRecord {
                key: EntityKey::new(kind, &label),
                label,
                aliases: Vec::new(),
                fields,
                updated_ms: now_ms,
            },
        ));
    }
    Ok((out, skipped))
}

/// textcat's metadata JSON as named fields; a value that isn't a string
/// keeps its JSON text.
fn fields(metadata: &str) -> BTreeMap<String, String> {
    match serde_json::from_str::<Value>(metadata) {
        Ok(Value::Object(map)) => map
            .into_iter()
            .filter_map(|(name, value)| match value {
                Value::Null => None,
                Value::String(s) if s.trim().is_empty() => None,
                Value::String(s) => Some((name, s)),
                other => Some((name, other.to_string())),
            })
            .collect(),
        Ok(Value::Null) => BTreeMap::new(),
        Ok(other) => BTreeMap::from([("metadata".to_owned(), other.to_string())]),
        Err(_) if metadata.trim().is_empty() => BTreeMap::new(),
        Err(_) => BTreeMap::from([("metadata".to_owned(), metadata.to_owned())]),
    }
}

fn aliases(conn: &Connection) -> Result<HashMap<String, Vec<String>>, rusqlite::Error> {
    let have = columns(conn, "alias")?;
    let (Some(entity), Some(name)) = (
        pick(&have, &["entity_id", "entity"]),
        pick(&have, &["alias", "label", "name"]),
    ) else {
        return Ok(HashMap::new());
    };
    let sql = format!("SELECT \"{entity}\", \"{name}\" FROM alias");
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    while let Some(row) = rows.next()? {
        if let (Some(id), Some(alias)) = (text(row.get_ref(0)?), text(row.get_ref(1)?)) {
            out.entry(id).or_default().push(alias);
        }
    }
    Ok(out)
}
