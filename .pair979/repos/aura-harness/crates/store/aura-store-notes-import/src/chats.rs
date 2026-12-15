//! `chats.sqlite3`: each chat (`chat`) and its turns (`turn`, by
//! `position`). A chat belongs to the note at its `document_path`; one
//! whose note is in none of the roots is passed over.

use crate::error::{sqlite, ImportError};
use crate::sqlite::{columns, open_copy, pick, text};
use aura_core_notes::chats::{ArchivedChat, ArchivedTurn, ChatRole};
use aura_store_notes::Roots;
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::Path;

/// Each chat of a note in `roots`, and how many rows were passed over.
pub(crate) fn read(path: &Path, roots: &Roots) -> Result<(Vec<ArchivedChat>, usize), ImportError> {
    let copy = open_copy(path)?;
    let mut turns = turns(&copy.conn).map_err(sqlite(path))?;
    let (heads, mut skipped) = chats(&copy.conn).map_err(sqlite(path))?;
    let mut out = Vec::with_capacity(heads.len());
    for head in heads {
        let Some(note) = roots.locate(Path::new(&head.document)) else {
            skipped += 1;
            continue;
        };
        if !ArchivedChat::valid_id(&head.id) {
            skipped += 1;
            continue;
        }
        let mut chat_turns = turns.remove(&head.id).unwrap_or_default();
        chat_turns.sort_by_key(|(position, _)| *position);
        out.push(ArchivedChat {
            title: head.title.unwrap_or_else(|| note.path.stem().to_owned()),
            id: head.id,
            note,
            model: head.model,
            turns: chat_turns.into_iter().map(|(_, turn)| turn).collect(),
        });
    }
    Ok((out, skipped))
}

struct Head {
    id: String,
    document: String,
    title: Option<String>,
    model: Option<String>,
}

fn chats(conn: &Connection) -> Result<(Vec<Head>, usize), rusqlite::Error> {
    let have = columns(conn, "chat")?;
    let Some(document) = pick(&have, &["document_path", "path"]) else {
        return Ok((Vec::new(), 0));
    };
    let id = pick(&have, &["id"]).unwrap_or("rowid");
    let optional =
        |name| pick(&have, &[name]).map_or_else(|| "NULL".to_owned(), |c| format!("\"{c}\""));
    let sql = format!(
        "SELECT \"{id}\", \"{document}\", {}, {} FROM chat",
        optional("title"),
        optional("model")
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let (mut heads, mut skipped) = (Vec::new(), 0);
    while let Some(row) = rows.next()? {
        match (text(row.get_ref(0)?), text(row.get_ref(1)?)) {
            (Some(id), Some(document)) => heads.push(Head {
                id,
                document,
                title: text(row.get_ref(2)?).filter(|t| !t.trim().is_empty()),
                model: text(row.get_ref(3)?),
            }),
            _ => skipped += 1,
        }
    }
    Ok((heads, skipped))
}

type Turns = HashMap<String, Vec<(i64, ArchivedTurn)>>;

fn turns(conn: &Connection) -> Result<Turns, rusqlite::Error> {
    let have = columns(conn, "turn")?;
    let (Some(chat), Some(role), Some(body)) = (
        pick(&have, &["chat_id"]),
        pick(&have, &["role"]),
        pick(&have, &["text", "content"]),
    ) else {
        return Ok(HashMap::new());
    };
    let optional =
        |name| pick(&have, &[name]).map_or_else(|| "NULL".to_owned(), |c| format!("\"{c}\""));
    let sql = format!(
        "SELECT \"{chat}\", {}, \"{role}\", \"{body}\", {}, {} FROM turn",
        optional("position"),
        optional("attached_name"),
        optional("tools")
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let mut out: Turns = HashMap::new();
    let mut order = 0_i64;
    while let Some(row) = rows.next()? {
        order += 1;
        let (Some(chat), Some(role), Some(text_body)) = (
            text(row.get_ref(0)?),
            text(row.get_ref(2)?),
            text(row.get_ref(3)?),
        ) else {
            continue;
        };
        let position = text(row.get_ref(1)?)
            .and_then(|p| p.parse().ok())
            .unwrap_or(order);
        let role = if role.eq_ignore_ascii_case("user") {
            ChatRole::User
        } else {
            ChatRole::Assistant
        };
        let turn = ArchivedTurn {
            role,
            text: text_body,
            attached_name: text(row.get_ref(4)?).filter(|n| !n.is_empty()),
            tools: text(row.get_ref(5)?).filter(|t| !t.is_empty() && t != "[]" && t != "null"),
        };
        out.entry(chat).or_default().push((position, turn));
    }
    Ok(out)
}
