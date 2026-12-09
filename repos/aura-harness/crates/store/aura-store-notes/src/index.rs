//! The entity index: who and what the notes mention, rebuilt from the
//! files. textcat kept it in `entities.sqlite3` with FTS5; here it is
//! held in memory, built by a scan when Notes opens and kept current as
//! notes change. A file is indexed again only when its hash changed.
//! What the user wrote about an entity in Details is not here: it is
//! kept in `aura-store-db`'s `note_entities`.

use crate::files::digest;
use crate::roots::Root;
use crate::tree::walk;
use aura_core_notes::entities::canonical_link;
use aura_core_notes::mentions::{directives, mentions};
use aura_core_notes::search::score;
use aura_core_notes::{Directive, EntityKey, EntityKind, FileKind, Mention, NoteRef};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

/// Largest file the index reads.
pub const INDEX_LIMIT_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
struct Indexed {
    digest: String,
    mentions: Vec<Mention>,
    directives: Vec<Directive>,
}

/// An entity and how much it is mentioned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitySummary {
    /// Its key
    pub key: EntityKey,
    /// Its label as first written
    pub label: String,
    /// Notes mentioning it
    pub notes: usize,
    /// Mentions of it
    pub mentions: usize,
}

/// A mention of an entity: Details' backlinks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backlink {
    /// The note holding it
    pub note: NoteRef,
    /// Its 0-based line
    pub line: u32,
    /// Its bytes in the note
    pub range: Range<usize>,
}

/// Mentions, directives and files of every indexed note.
#[derive(Debug, Clone, Default)]
pub struct NoteIndex {
    files: HashMap<NoteRef, Indexed>,
    agents: HashSet<String>,
}

impl NoteIndex {
    /// An empty index that takes `@` labels in `agents` (canonical, as
    /// `sidekick` or `claude`) for agents.
    #[must_use]
    pub fn new(agents: impl IntoIterator<Item = String>) -> Self {
        Self {
            files: HashMap::new(),
            agents: agents.into_iter().collect(),
        }
    }

    /// The agents' labels changed (one was made or archived).
    pub fn set_agents(&mut self, agents: impl IntoIterator<Item = String>) {
        self.agents = agents.into_iter().collect();
    }

    /// How many files are indexed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether nothing is indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Index `note` holding `text` whose bytes hash to `digest`. Returns
    /// whether it was read again: it isn't when its hash is the one
    /// indexed.
    pub fn update(&mut self, note: &NoteRef, digest: &str, text: &str) -> bool {
        if self
            .files
            .get(note)
            .is_some_and(|have| have.digest == digest)
        {
            return false;
        }
        let indexed = Indexed {
            digest: digest.to_owned(),
            mentions: mentions(text),
            directives: directives(text),
        };
        self.files.insert(note.clone(), indexed);
        true
    }

    /// Forget `note`, or every note in a folder of that path.
    pub fn remove(&mut self, note: &NoteRef) {
        self.files
            .retain(|have, _| have.root != note.root || !have.path.starts_with(&note.path));
    }

    /// `from` (a file or folder) is now `to`.
    pub fn rename(&mut self, from: &NoteRef, to: &NoteRef) {
        let moved: Vec<NoteRef> = self
            .files
            .keys()
            .filter(|have| have.root == from.root && have.path.starts_with(&from.path))
            .cloned()
            .collect();
        for old in moved {
            let rest = &old.path.as_str()[from.path.as_str().len()..];
            let Ok(path) = aura_core_notes::NotePath::new(&format!("{}{rest}", to.path)) else {
                continue;
            };
            if let Some(indexed) = self.files.remove(&old) {
                self.files
                    .insert(NoteRef::new(to.root.clone(), path), indexed);
            }
        }
    }

    /// Read every text file of `root` into the index; returns how many
    /// were read again. Blocking: run it off the async threads.
    pub fn scan_root(&mut self, root: &Root) -> usize {
        let mut seen = HashSet::new();
        let mut read = 0;
        for entry in walk(root) {
            let note = NoteRef::new(root.id.clone(), entry.path.clone());
            seen.insert(note.clone());
            let text_kind = matches!(entry.kind, Some(FileKind::Markdown | FileKind::PlainText));
            if !text_kind || entry.byte_len > INDEX_LIMIT_BYTES {
                continue;
            }
            let Ok(file) = root.resolve(&entry.path) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&file) else {
                continue;
            };
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            read += usize::from(self.update(&note, &digest(&bytes), text));
        }
        self.files
            .retain(|note, _| note.root != root.id || seen.contains(note));
        read
    }

    fn key_of(&self, mention: &Mention) -> EntityKey {
        let kind = EntityKind::of(mention.sigil, self.agents.contains(&mention.canonical));
        EntityKey {
            kind,
            canonical: mention.canonical.clone(),
        }
    }

    /// Every entity of `kind` (every kind when `None`), by label.
    #[must_use]
    pub fn entities(&self, kind: Option<EntityKind>) -> Vec<EntitySummary> {
        let mut all: BTreeMap<EntityKey, EntitySummary> = BTreeMap::new();
        for indexed in self.files.values() {
            let mut counted = HashSet::new();
            for mention in &indexed.mentions {
                let key = self.key_of(mention);
                if kind.is_some_and(|kind| kind != key.kind) {
                    continue;
                }
                let summary = all.entry(key.clone()).or_insert_with(|| EntitySummary {
                    key: key.clone(),
                    label: mention.label.clone(),
                    notes: 0,
                    mentions: 0,
                });
                summary.mentions += 1;
                if counted.insert(key) {
                    summary.notes += 1;
                }
            }
        }
        let mut list: Vec<EntitySummary> = all.into_values().collect();
        list.sort_by_key(|e| e.label.to_lowercase());
        list
    }

    /// Every mention of `key`, by note then line.
    #[must_use]
    pub fn backlinks(&self, key: &EntityKey) -> Vec<Backlink> {
        let mut links: Vec<Backlink> = self
            .files
            .iter()
            .flat_map(|(note, indexed)| {
                indexed
                    .mentions
                    .iter()
                    .filter(|mention| &self.key_of(mention) == key)
                    .map(|mention| Backlink {
                        note: note.clone(),
                        line: mention.line,
                        range: mention.range.clone(),
                    })
            })
            .collect();
        links.sort_by(|a, b| (&a.note, a.line).cmp(&(&b.note, b.line)));
        links
    }

    /// Every directive to agent `canonical`, by note then line.
    #[must_use]
    pub fn directives_to(&self, canonical: &str) -> Vec<(NoteRef, Directive)> {
        let mut found: Vec<(NoteRef, Directive)> = self
            .files
            .iter()
            .flat_map(|(note, indexed)| {
                indexed
                    .directives
                    .iter()
                    .filter(|d| d.canonical == canonical)
                    .map(|d| (note.clone(), d.clone()))
            })
            .collect();
        found.sort_by(|a, b| (&a.0, a.1.line).cmp(&(&b.0, b.1.line)));
        found
    }

    /// Entities whose label matches `query`, best first, at most `limit`.
    #[must_use]
    pub fn search_labels(&self, query: &str, limit: usize) -> Vec<EntitySummary> {
        let mut scored: Vec<(u32, EntitySummary)> = self
            .entities(None)
            .into_iter()
            .filter_map(|e| score(query, &e.label).map(|s| (s, e)))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
        scored.into_iter().take(limit).map(|(_, e)| e).collect()
    }

    /// The note a `[[link]]` with canonical target `canonical` names: the
    /// note at that path (without `.md`), else the first by path whose
    /// name is it.
    #[must_use]
    pub fn resolve_link(&self, canonical: &str) -> Option<NoteRef> {
        let mut notes: Vec<&NoteRef> = self.files.keys().collect();
        notes.sort();
        let by_path = notes
            .iter()
            .find(|note| canonical_link(note.path.as_str()) == canonical);
        by_path
            .or_else(|| {
                notes
                    .iter()
                    .find(|note| canonical_link(note.path.file_name()) == canonical)
            })
            .map(|note| (*note).clone())
    }
}
