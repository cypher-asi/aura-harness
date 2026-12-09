//! The first run's offer: textcat's roots are found, and the user is
//! asked once whether Notes should open them and import what textcat
//! keeps of its own (Details' fields, past chats, the editor settings).

use super::service::{now_ms, Service};
use super::TextcatSource;
use aura_store_notes_import::{import, TextcatHome};
use aura_ui::events::NotesUpdate;

impl Service {
    fn textcat_home(&self) -> Option<TextcatHome> {
        match &self.paths.textcat {
            TextcatSource::Discover => TextcatHome::discover(),
            TextcatSource::At(dir) => TextcatHome::in_dir(dir, None),
            TextcatSource::None => None,
        }
    }

    /// Offer textcat's roots if textcat is here and has some; returns
    /// whether it offered. Without textcat the offer is spent.
    pub(super) fn offer_textcat(&mut self) -> bool {
        let found = self
            .textcat_home()
            .and_then(|home| import_settings(&home).ok())
            .map(|settings| settings.roots)
            .filter(|roots| !roots.is_empty());
        match found {
            Some(roots) => {
                self.send(NotesUpdate::TextcatOffer { roots });
                true
            }
            None => {
                self.config.settings.textcat_offered = true;
                let _ = self
                    .config
                    .save(&self.paths.dir)
                    .map_err(super::service::log("saving notes config"));
                false
            }
        }
    }

    /// The user answered the offer: open textcat's roots and import, or
    /// not; either way it isn't asked again, and Notes opens.
    pub(super) fn answer_textcat(&mut self, accept: bool) -> Result<(), String> {
        self.config.settings.textcat_offered = true;
        if accept {
            if let Some(home) = self.textcat_home() {
                self.import_textcat(&home)?;
            }
        }
        self.config.save(&self.paths.dir)?;
        self.roots = self.config.roots();
        self.open_app()
    }

    fn import_textcat(&mut self, home: &TextcatHome) -> Result<(), String> {
        let settings = import_settings(home).map_err(|e| e.to_string())?;
        for dir in settings.roots.iter().filter(|dir| dir.is_dir()) {
            self.config.add_root(dir.clone());
        }
        let offered = self.config.settings.textcat_offered;
        self.config.settings = settings.notes;
        self.config.settings.textcat_offered = offered;
        let roots = self.config.roots();
        let read = import(home, &roots, now_ms()).map_err(|e| e.to_string())?;
        if let Some(db) = &self.db {
            let entities = db
                .entities
                .put_missing(&read.entities)
                .map_err(|e| e.to_string())?;
            let chats = db.chats.import(&read.chats).map_err(|e| e.to_string())?;
            tracing::info!(
                entities,
                chats,
                skipped = read.skipped,
                "imported textcat's data"
            );
        }
        self.roots = roots;
        self.start_watcher();
        self.indexed = false;
        Ok(())
    }
}

fn import_settings(
    home: &TextcatHome,
) -> Result<aura_store_notes_import::TextcatSettings, aura_store_notes_import::ImportError> {
    aura_store_notes_import::read_settings(&home.settings)
}
