//! The left panel's rows: the search field, then either what a search
//! found or Recent, each root's folder tree, and the people, topics and
//! agents the notes mention.

use super::{App, NotesState};
use aura_core_notes::listing::EntitySummary;
use aura_core_notes::{EntityKind, FileKind, NotePath, NoteRef, RootId};
use aura_ui::events::NotesRequest;

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotesRow {
    /// The search field
    Search,
    /// The first run's offer to open textcat's roots
    Offer,
    /// A heading over the rows under it
    Heading(String),
    /// "New note" named after the query, at the top of a search
    CreateNamed(String),
    /// A note, at a depth in its tree (0 outside a tree)
    Note { note: NoteRef, depth: usize },
    /// A note whose text holds the query, and the line that does
    Hit { note: NoteRef, line: String },
    /// A root, open or folded
    Root {
        id: RootId,
        name: String,
        open: bool,
    },
    /// A folder, open or folded
    Folder {
        note: NoteRef,
        depth: usize,
        open: bool,
    },
    /// A person, topic or agent
    Entity(EntitySummary),
    /// A line saying something, such as an empty root
    Info(String),
}

impl NotesRow {
    /// Whether the row can be picked (headings and lines can't).
    #[must_use]
    pub(crate) const fn pickable(&self) -> bool {
        !matches!(self, Self::Heading(_) | Self::Info(_))
    }
}

impl NotesState {
    /// Every row, in order.
    #[must_use]
    pub(crate) fn rows(&self) -> Vec<NotesRow> {
        let mut rows = vec![NotesRow::Search];
        if self.offer.is_some() {
            rows.push(NotesRow::Offer);
            return rows;
        }
        match &self.search {
            Some(found) if !self.query.trim().is_empty() => self.found_rows(found, &mut rows),
            _ => self.browse_rows(&mut rows),
        }
        rows
    }

    fn found_rows(&self, found: &aura_ui::events::NotesSearch, rows: &mut Vec<NotesRow>) {
        rows.push(NotesRow::CreateNamed(self.query.trim().to_owned()));
        if !found.names.is_empty() {
            rows.push(NotesRow::Heading("Notes".into()));
            rows.extend(found.names.iter().map(|note| NotesRow::Note {
                note: note.clone(),
                depth: 0,
            }));
        }
        if !found.contents.is_empty() {
            rows.push(NotesRow::Heading("In text".into()));
            for hit in &found.contents {
                let line = hit
                    .lines
                    .first()
                    .map(|l| l.snippet.clone())
                    .unwrap_or_default();
                rows.push(NotesRow::Hit {
                    note: hit.note.clone(),
                    line,
                });
            }
        }
        if !found.entities.is_empty() {
            rows.push(NotesRow::Heading("Tags and people".into()));
            rows.extend(found.entities.iter().cloned().map(NotesRow::Entity));
        }
    }

    fn browse_rows(&self, rows: &mut Vec<NotesRow>) {
        if !self.recent.is_empty() {
            rows.push(NotesRow::Heading("Recent".into()));
            rows.extend(self.recent.iter().map(|note| NotesRow::Note {
                note: note.clone(),
                depth: 0,
            }));
        }
        for root in &self.roots {
            let open = self.root_open(&root.id);
            rows.push(NotesRow::Root {
                id: root.id.clone(),
                name: root.name.clone(),
                open,
            });
            if open {
                self.tree_rows(&root.id, None, 1, rows);
            }
        }
        for (kind, heading) in [
            (EntityKind::Person, "People"),
            (EntityKind::Topic, "Topics"),
            (EntityKind::Agent, "Agents"),
        ] {
            let of_kind: Vec<&EntitySummary> = self
                .entities
                .iter()
                .filter(|e| e.key.kind == kind)
                .collect();
            if !of_kind.is_empty() {
                rows.push(NotesRow::Heading(heading.into()));
                rows.extend(of_kind.into_iter().cloned().map(NotesRow::Entity));
            }
        }
    }

    /// The rows of `folder` of `root` and of its open folders under it.
    fn tree_rows(
        &self,
        root: &RootId,
        folder: Option<&NotePath>,
        depth: usize,
        rows: &mut Vec<NotesRow>,
    ) {
        let Some(entries) = self.folders.get(&(root.clone(), folder.cloned())) else {
            rows.push(NotesRow::Info("Reading…".into()));
            return;
        };
        if entries.is_empty() && folder.is_none() {
            rows.push(NotesRow::Info("No notes yet: press n for one".into()));
        }
        for entry in entries {
            let note = NoteRef::new(root.clone(), entry.path.clone());
            if entry.folder {
                let open = self.open_folders.contains(&note);
                rows.push(NotesRow::Folder {
                    note: note.clone(),
                    depth,
                    open,
                });
                if open {
                    self.tree_rows(root, Some(&entry.path), depth + 1, rows);
                }
            } else if entry.kind.is_some_and(FileKind::is_text) || entry.kind.is_none() {
                rows.push(NotesRow::Note { note, depth });
            }
        }
    }

    /// The folders shown open whose entries aren't read yet: each root's
    /// top and each open folder.
    pub(crate) fn missing_folders(&self) -> Vec<(RootId, Option<NotePath>)> {
        let mut wanted: Vec<(RootId, Option<NotePath>)> = self
            .roots
            .iter()
            .filter(|root| self.root_open(&root.id))
            .map(|root| (root.id.clone(), None))
            .collect();
        wanted.extend(
            self.open_folders
                .iter()
                .map(|note| (note.root.clone(), Some(note.path.clone()))),
        );
        wanted.retain(|key| !self.folders.contains_key(key));
        wanted
    }
}

impl App {
    /// Ask for the open folders not read yet, once each until read.
    pub(crate) fn ask_missing_folders(&mut self) {
        let missing = self.shell.notes.missing_folders();
        for (root, folder) in missing {
            let key = (root.clone(), folder.clone());
            if self.shell.notes.asked_folders.insert(key) {
                self.notes_request(NotesRequest::ListFolder { root, folder });
            }
        }
    }
}
