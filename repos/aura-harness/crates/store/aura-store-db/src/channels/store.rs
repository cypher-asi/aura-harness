//! Channel records: create, read, list, update (renames are in
//! `rename`) and archive, the
//! coordinator's last-read marker, and the fault-injected create.

use super::keys::{channel_key, seen_key, slug_key, CHANNEL_PREFIX};
use super::validate::{valid_slug, validate_id, validate_project_id, validate_update};
use super::{
    lock, ChannelError, ChannelRecord, ChannelStore, ChannelUpdate, MemberRecord, MemberRole,
    NewChannel,
};
use crate::agents::{AgentRecord, AgentStore, RegistryDiff};
use crate::cf;
use aura_core_types::AgentId;
use chrono::{DateTime, Utc};
use rocksdb::WriteBatch;
use std::sync::{Arc, Mutex};

/// Apply the fields `update` sets to `record`, but its slug, which
/// [`ChannelStore::stage_slug`] moves.
fn apply_update(record: &mut ChannelRecord, update: ChannelUpdate) {
    if let Some(title) = update.title {
        record.title = title;
    }
    if let Some(description) = update.description {
        record.description = description;
    }
    if let Some(project_id) = update.project_id {
        if record.project_id != project_id {
            record.working_folder = None;
        }
        record.project_id = project_id;
    }
    if let Some(folder) = update.working_folder {
        record.working_folder = folder;
    }
    if let Some(placement) = update.placement {
        record.placement = placement;
    }
    if let Some(target_branch) = update.target_branch {
        record.target_branch = target_branch;
    }
}

impl ChannelStore {
    /// Store sharing `store`'s database, sealing mode and write
    /// durability.
    #[must_use]
    pub fn for_store(store: &crate::RocksStore) -> Self {
        let db = Arc::clone(store.db_handle());
        let cipher = store.cipher().cloned();
        Self {
            agents: AgentStore::with_cipher(Arc::clone(&db), cipher.clone()),
            db,
            cipher,
            sync_writes: store.sync_writes(),
            write_lock: Arc::new(Mutex::new(())),
            last_post_seq: Arc::new(Mutex::new(None)),
        }
    }

    pub(super) fn require_channel(&self, id: &str) -> Result<ChannelRecord, ChannelError> {
        self.get(id)?
            .ok_or_else(|| ChannelError::UnknownChannel(id.to_string()))
    }

    /// Create a channel run by `coordinator`, committing the channel (and
    /// its project, if any), its slug, the coordinator's agent row and
    /// its membership in one batch.
    ///
    /// # Errors
    /// [`ChannelError::InvalidSlug`], [`ChannelError::SlugTaken`],
    /// [`ChannelError::InvalidProjectId`] for an empty or blank project
    /// id, [`ChannelError::AlreadyMember`] when the coordinator is in a
    /// channel, [`ChannelError::Agent`] when its record breaks the agent
    /// key invariants; store, sealing and encoding failures. Nothing is
    /// written on error.
    pub fn create(
        &self,
        new: NewChannel,
        coordinator: &AgentRecord,
        now: DateTime<Utc>,
    ) -> Result<ChannelRecord, ChannelError> {
        let _guard = lock(&self.write_lock);
        let (record, batch, _) = self.prepare_create(new, coordinator, now)?;
        self.commit(batch, &format!("channel {}", record.id))?;
        tracing::info!(
            channel_id = %record.id,
            coordinator = %record.coordinator.to_hex(),
            "channel created"
        );
        Ok(record)
    }

    /// Validate, then build the full create batch and the partial one
    /// (just the agent row) a non-atomic writer would have committed.
    fn prepare_create(
        &self,
        new: NewChannel,
        coordinator: &AgentRecord,
        now: DateTime<Utc>,
    ) -> Result<(ChannelRecord, WriteBatch, WriteBatch), ChannelError> {
        let agent = coordinator.agent_id;
        self.check_create(&new, &agent)?;
        let record = ChannelRecord {
            id: uuid::Uuid::new_v4().to_string(),
            slug: new.slug,
            title: new.title,
            description: new.description,
            coordinator: agent,
            created_at: now,
            updated_at: now,
            archived: false,
            project_id: new.project_id,
            working_folder: new.working_folder,
            placement: new.placement,
            target_branch: new.target_branch,
            created_slug: None,
        };
        let member = MemberRecord {
            agent_id: agent,
            role: MemberRole::Coordinator,
            parent: None,
            joined_at: now,
            placement: None,
        };
        let (full, partial) = self.stage_create(&record, &member, coordinator)?;
        Ok((record, full, partial))
    }

    /// Refuse a create with a bad slug or project id, a taken slug, or a
    /// coordinator already in a channel.
    fn check_create(&self, new: &NewChannel, agent: &AgentId) -> Result<(), ChannelError> {
        if !valid_slug(&new.slug) {
            return Err(ChannelError::InvalidSlug(new.slug.clone()));
        }
        if let Some(project_id) = &new.project_id {
            validate_project_id(project_id)?;
        }
        let slugs = self.cf(cf::CHANNELS)?;
        let taken = self
            .db
            .get_cf(&slugs, slug_key(&new.slug))
            .map_err(|source| ChannelError::Backend {
                context: format!("reading slug {}", new.slug),
                source,
            })?;
        if taken.is_some() {
            return Err(ChannelError::SlugTaken(new.slug.clone()));
        }
        if let Some(channel) = self.channel_of(agent)? {
            return Err(ChannelError::AlreadyMember {
                agent: agent.to_hex(),
                channel,
            });
        }
        Ok(())
    }

    /// The full create batch (agent row, channel, slug, membership) and
    /// the partial one holding just the agent row.
    fn stage_create(
        &self,
        record: &ChannelRecord,
        member: &MemberRecord,
        coordinator: &AgentRecord,
    ) -> Result<(WriteBatch, WriteBatch), ChannelError> {
        let diff = RegistryDiff {
            agents_put: vec![coordinator.clone()],
            ..RegistryDiff::default()
        };
        let what = format!("channel {}", record.id);
        let channel_value = self.encode(record, &what)?;
        let slug_value = self.encode(&record.id, &format!("slug {}", record.slug))?;
        let channels = self.cf(cf::CHANNELS)?;

        let mut partial = WriteBatch::default();
        self.agents.stage(&diff, &mut partial)?;
        let mut full = WriteBatch::default();
        self.agents.stage(&diff, &mut full)?;
        full.put_cf(&channels, channel_key(&record.id), channel_value);
        full.put_cf(&channels, slug_key(&record.slug), slug_value);
        self.stage_member(&record.id, member, &mut full)?;
        Ok((full, partial))
    }

    /// The channel with `id`.
    ///
    /// # Errors
    /// [`ChannelError::InvalidId`]; store, unsealing and decoding
    /// failures.
    pub fn get(&self, id: &str) -> Result<Option<ChannelRecord>, ChannelError> {
        validate_id(id)?;
        self.read(cf::CHANNELS, &channel_key(id), &format!("channel {id}"))
    }

    /// The channel with `slug`, if any.
    ///
    /// # Errors
    /// Store, unsealing and decoding failures.
    pub fn by_slug(&self, slug: &str) -> Result<Option<ChannelRecord>, ChannelError> {
        if !valid_slug(slug) {
            return Ok(None);
        }
        let Some(id) =
            self.read::<String>(cf::CHANNELS, &slug_key(slug), &format!("slug {slug}"))?
        else {
            return Ok(None);
        };
        let record = self.get(&id)?;
        if record.is_none() {
            tracing::warn!(slug, channel_id = %id, "slug index points at a missing channel");
        }
        Ok(record)
    }

    /// Every channel, archived ones included, sorted by `created_at`,
    /// ties by slug.
    ///
    /// # Errors
    /// Store, unsealing and decoding failures.
    pub fn list(&self) -> Result<Vec<ChannelRecord>, ChannelError> {
        let rows = self.scan(cf::CHANNELS, CHANNEL_PREFIX, CHANNEL_PREFIX, "channels")?;
        let mut channels = Vec::with_capacity(rows.len());
        for (key, value) in rows {
            let id = String::from_utf8_lossy(key.get(CHANNEL_PREFIX.len()..).unwrap_or_default());
            let record: ChannelRecord = self.decode(&value, &format!("channel {id}"))?;
            if record.id != id {
                tracing::warn!(channel_id = %id, "skipping channel row whose key is not its id");
                continue;
            }
            channels.push(record);
        }
        channels.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.slug.cmp(&b.slug))
        });
        Ok(channels)
    }

    /// Change the slug, title, description, project, placement and/or
    /// target branch of channel `id`, stamping `updated_at` with `now`.
    ///
    /// A new slug must be free: see [`Self::update_with`].
    ///
    /// # Errors
    /// As [`Self::update_with`]. Nothing is written on error.
    pub fn update(
        &self,
        id: &str,
        update: ChannelUpdate,
        now: DateTime<Utc>,
    ) -> Result<ChannelRecord, ChannelError> {
        self.update_with(id, update, now, |_| Ok::<(), ChannelError>(()))
    }

    /// Apply `update` to channel `id` as [`Self::update`] does, with the
    /// rows `extra` stages (another store's, e.g. agents a project change
    /// moves) in the same batch. Returns the record as written.
    ///
    /// Holds the write lock from reading the record to the commit, as
    /// [`Self::create`] does, so a rename's check that its slug is free
    /// and its write can't interleave with another rename, a create or an
    /// archive. A new slug is free when no channel has it, or it is one
    /// the channel itself had; the old slug keeps leading to the channel
    /// (see the [module docs](super#invariants)).
    ///
    /// # Errors
    /// [`ChannelError::InvalidSlug`], [`ChannelError::SlugTaken`],
    /// [`ChannelError::InvalidProjectId`] for an empty or blank project
    /// id, [`ChannelError::InvalidId`], [`ChannelError::UnknownChannel`];
    /// store, sealing and encoding failures; whatever `extra` returns.
    /// Nothing is written on error.
    pub fn update_with<E: From<ChannelError>>(
        &self,
        id: &str,
        mut update: ChannelUpdate,
        now: DateTime<Utc>,
        extra: impl FnOnce(&mut WriteBatch) -> Result<(), E>,
    ) -> Result<ChannelRecord, E> {
        validate_update(&update)?;
        let _guard = lock(&self.write_lock);
        let mut record = self.require_channel(id)?;
        let mut batch = WriteBatch::default();
        if let Some(slug) = update.slug.take() {
            self.stage_slug(&mut record, &slug, &mut batch)?;
        }
        apply_update(&mut record, update);
        self.stage_record(&mut record, now, &mut batch)?;
        extra(&mut batch)?;
        self.commit(batch, &format!("channel {id}"))?;
        Ok(record)
    }

    /// Move channel `id` to the Archive. It keeps its slug and members.
    ///
    /// # Errors
    /// [`ChannelError::UnknownChannel`]; store, sealing and encoding
    /// failures.
    pub fn archive(&self, id: &str, now: DateTime<Utc>) -> Result<ChannelRecord, ChannelError> {
        let _guard = lock(&self.write_lock);
        let mut record = self.require_channel(id)?;
        record.archived = true;
        let mut batch = WriteBatch::default();
        self.stage_record(&mut record, now, &mut batch)?;
        self.commit(batch, &format!("channel {id}"))?;
        Ok(record)
    }

    /// Stamp `record`'s `updated_at` with `now` and put its `c/` row into
    /// `batch`. `batch` is untouched on error.
    fn stage_record(
        &self,
        record: &mut ChannelRecord,
        now: DateTime<Utc>,
        batch: &mut WriteBatch,
    ) -> Result<(), ChannelError> {
        record.updated_at = now;
        let value = self.encode(record, &format!("channel {}", record.id))?;
        let channels = self.cf(cf::CHANNELS)?;
        batch.put_cf(&channels, channel_key(&record.id), value);
        Ok(())
    }

    /// When the coordinator of channel `channel_id` last read the
    /// channel's activity, in Unix milliseconds; `None` when it never did.
    ///
    /// # Errors
    /// [`ChannelError::InvalidId`]; store failures.
    pub fn seen(&self, channel_id: &str) -> Result<Option<u64>, ChannelError> {
        validate_id(channel_id)?;
        self.read(
            cf::CHANNELS,
            &seen_key(channel_id),
            &format!("last read of channel {channel_id}"),
        )
    }

    /// Record that the coordinator of channel `channel_id` read its
    /// activity up to `at_ms`.
    ///
    /// # Errors
    /// [`ChannelError::InvalidId`]; sealing, encoding and store failures.
    pub fn set_seen(&self, channel_id: &str, at_ms: u64) -> Result<(), ChannelError> {
        validate_id(channel_id)?;
        let what = format!("last read of channel {channel_id}");
        let mut batch = WriteBatch::default();
        batch.put_cf(
            &self.cf(cf::CHANNELS)?,
            seen_key(channel_id),
            self.encode(&at_ms, &what)?,
        );
        self.commit(batch, &what)
    }
}

#[doc(hidden)]
impl ChannelStore {
    /// Fault-injected variant of [`Self::create`]; see
    /// [`crate::FaultAt`]. `BeforeBatchWrite` writes nothing,
    /// `AfterBatchWrite` commits the whole channel, and `InsideBatch`
    /// commits only the coordinator's agent row, the partial state a
    /// non-atomic writer leaves.
    ///
    /// # Errors
    /// Always fails: with [`ChannelError::InjectedFault`] once the writes
    /// of the fault mode are done, or earlier with the error that stopped
    /// them.
    pub fn create_with_fault(
        &self,
        new: NewChannel,
        coordinator: &AgentRecord,
        now: DateTime<Utc>,
        fault: crate::FaultAt,
    ) -> Result<ChannelRecord, ChannelError> {
        let _guard = lock(&self.write_lock);
        let (_, full, partial) = self.prepare_create(new, coordinator, now)?;
        match crate::rocks_store::write_batch_with_fault(
            &self.db,
            &self.write_opts(),
            full,
            partial,
            fault,
        ) {
            crate::rocks_store::FaultWriteError::Injected(fault) => {
                Err(ChannelError::InjectedFault(fault))
            }
            crate::rocks_store::FaultWriteError::Write(source) => Err(ChannelError::Backend {
                context: "writing channel batch".to_string(),
                source,
            }),
        }
    }
}
