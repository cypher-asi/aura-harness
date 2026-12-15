//! The in-memory [`RegistryFile`] as rows of [`aura_store_db::AgentStore`],
//! and the diff that brings the stored rows up to date with it.
//!
//! # Mapping
//!
//! * List order is the order of the `Vec`s: an entry at index `i` is
//!   stored with `position = i * POSITION_STEP`, and loading sorts by
//!   position, so the order round-trips.
//! * In memory, parents and the active agent are ZNS ids; stored, they
//!   are [`AgentId`]s. A parent naming a registered agent becomes that
//!   agent's id. A parent naming no registered agent (a dangling link)
//!   is kept: it is stored as [`derive_agent_id`] of the ZNS id, and read
//!   back as the placeholder `agent-id:<hex>`, which maps back to the
//!   same id. So a dangling parent stays `Some(..)` (which
//!   [`super::RegisteredAgent::is_spawned_instance`] relies on) and the
//!   rows stay byte-stable across loads.
//! * An active agent that is no registered agent loads as `None`.

use super::{
    code, AgentRegistry, AgentRegistryError, IdCache, Project, RegisteredAgent, RegistryFile,
};
use aura_core_types::AgentId;
use aura_store_db::agents::{
    derive_agent_id, AgentRecord, ProjectRecord, RegistryDiff, RegistryMeta, RegistrySnapshot,
};
use std::collections::{HashMap, HashSet};

/// Gap between the positions of neighbouring entries, leaving room to
/// insert between them later without renumbering.
const POSITION_STEP: u64 = 1024;
/// How a parent that names no registered agent is held in memory.
const PLACEHOLDER_PREFIX: &str = "agent-id:";

/// The rows a [`RegistryFile`] is stored as.
#[derive(Debug, Clone)]
pub(super) struct Rows {
    pub(super) agents: Vec<AgentRecord>,
    pub(super) projects: Vec<ProjectRecord>,
    pub(super) meta: RegistryMeta,
}

fn position(index: usize) -> u64 {
    u64::try_from(index)
        .unwrap_or(u64::MAX)
        .saturating_mul(POSITION_STEP)
}

/// The id `link` (a parent or active agent, in memory) is stored as.
fn link_id(link: &str, by_zns: &HashMap<&str, AgentId>) -> AgentId {
    if let Some(id) = by_zns.get(link) {
        return *id;
    }
    link.strip_prefix(PLACEHOLDER_PREFIX)
        .and_then(|hex| AgentId::from_hex(hex).ok())
        .unwrap_or_else(|| derive_agent_id(link))
}

/// The ids of `file`'s agents by ZNS id, for [`agent_row`].
fn ids_by_zns(file: &RegistryFile) -> HashMap<&str, AgentId> {
    file.agents
        .iter()
        .map(|agent| (agent.zns_id.as_str(), agent.agent_id()))
        .collect()
}

/// `agent`'s row when it is at `index` in a registry whose agents are
/// `by_zns`.
fn agent_row(
    agent: &RegisteredAgent,
    index: usize,
    by_zns: &HashMap<&str, AgentId>,
) -> AgentRecord {
    AgentRecord {
        agent_id: agent.agent_id(),
        zns_id: agent.zns_id.clone(),
        name: agent.name.clone(),
        created_at: agent.created_at,
        position: position(index),
        definition: agent.definition.clone(),
        parent: agent.parent.as_deref().map(|p| link_id(p, by_zns)),
        project_id: agent.project_id.clone(),
        folder: agent.folder.clone(),
        archived: agent.archived,
        removed: agent.removed,
        title: agent.title.clone(),
        code: agent.code.clone(),
        subtitle: agent.subtitle.clone(),
        archived_at: agent.archived_at,
        spawned_by: agent.spawned_by.clone(),
        plan_limit_fallback: agent.plan_limit_fallback.clone(),
    }
}

/// The row `agent`, not yet in `file`, has once it is appended to it.
pub(super) fn appended_row(file: &RegistryFile, agent: &RegisteredAgent) -> AgentRecord {
    agent_row(agent, file.agents.len(), &ids_by_zns(file))
}

/// The rows `changed` (agents at their index in `file`, as they will be
/// once put back there) have in `file`. Parents are resolved against
/// `file`'s agents, so `changed` must keep the ZNS ids they have there.
pub(super) fn rows_at(
    file: &RegistryFile,
    changed: &[(usize, RegisteredAgent)],
) -> Vec<AgentRecord> {
    let by_zns = ids_by_zns(file);
    changed
        .iter()
        .map(|(index, agent)| agent_row(agent, *index, &by_zns))
        .collect()
}

/// `file` as rows, in its list order.
pub(super) fn to_rows(file: &RegistryFile) -> Rows {
    let by_zns = ids_by_zns(file);
    let agents = file
        .agents
        .iter()
        .enumerate()
        .map(|(index, agent)| agent_row(agent, index, &by_zns))
        .collect();
    let (projects, meta) = project_and_meta_rows(file, &by_zns);
    Rows {
        agents,
        projects,
        meta,
    }
}

/// The registry `snapshot` holds, in its position order.
pub(super) fn from_snapshot(snapshot: RegistrySnapshot) -> RegistryFile {
    let zns_of: HashMap<AgentId, String> = snapshot
        .agents
        .iter()
        .map(|agent| (agent.agent_id, agent.zns_id.clone()))
        .collect();
    let agents = snapshot
        .agents
        .into_iter()
        .map(|record| agent_of(record, &zns_of))
        .collect();
    let projects = snapshot
        .projects
        .into_iter()
        .map(|record| Project {
            id: record.id,
            folder: record.folder,
            created_at: record.created_at,
            removed: record.removed,
        })
        .collect();
    let meta = snapshot.meta.unwrap_or_default();
    RegistryFile {
        version: meta.version,
        active: meta.active.and_then(|id| zns_of.get(&id).cloned()),
        projects,
        agents,
        prefixes: code::PrefixTable::from_map(meta.prefixes),
        last_numbers: code::LastNumbers::from_map(meta.last_numbers),
    }
}

/// The agent of `record`, its parent named by the ZNS id in `zns_of`.
fn agent_of(record: AgentRecord, zns_of: &HashMap<AgentId, String>) -> RegisteredAgent {
    RegisteredAgent {
        parent: record.parent.map(|parent| {
            zns_of
                .get(&parent)
                .cloned()
                .unwrap_or_else(|| format!("{PLACEHOLDER_PREFIX}{}", parent.to_hex()))
        }),
        zns_id: record.zns_id,
        name: record.name,
        created_at: record.created_at,
        definition: record.definition,
        project_id: record.project_id,
        folder: record.folder,
        archived: record.archived,
        removed: record.removed,
        title: record.title,
        code: record.code,
        subtitle: record.subtitle,
        archived_at: record.archived_at,
        spawned_by: record.spawned_by,
        plan_limit_fallback: record.plan_limit_fallback,
        legacy_member_of: None,
        id: IdCache::default(),
    }
}

/// The rows last written to (or read from) the store, so a save writes
/// only what changed.
///
/// A save compares each agent with its stored row in place
/// ([`row_matches`]) and builds rows only for the agents that changed,
/// so a change to one agent of many costs one row, not an encoding of
/// every agent. Projects and the meta row are few and small, and are
/// still compared by their encoding.
#[derive(Debug, Clone, Default)]
pub(super) struct Persisted {
    agents: HashMap<AgentId, AgentRecord>,
    projects: HashMap<String, Vec<u8>>,
    meta: Option<Vec<u8>>,
}

/// Bytes `value` is compared by. Encoding these types cannot fail (no
/// maps with non-string keys); should it, the row counts as changed.
fn encoded<T: serde::Serialize>(value: &T) -> Vec<u8> {
    serde_json::to_vec(value).unwrap_or_default()
}

/// Whether `stored` is the row `agent`, at `index` in a registry whose
/// agents are `by_zns`, has: [`agent_row`] without building it. Every
/// field is named, so a field added to [`AgentRecord`] fails to compile
/// here until it is compared too.
fn row_matches(
    stored: &AgentRecord,
    agent: &RegisteredAgent,
    index: usize,
    by_zns: &HashMap<&str, AgentId>,
) -> bool {
    let AgentRecord {
        agent_id,
        zns_id,
        name,
        created_at,
        position: at,
        definition,
        parent,
        project_id,
        folder,
        archived,
        removed,
        title,
        code,
        subtitle,
        archived_at,
        spawned_by,
        plan_limit_fallback,
    } = stored;
    *agent_id == agent.agent_id()
        && *zns_id == agent.zns_id
        && *name == agent.name
        && *created_at == agent.created_at
        && *at == position(index)
        && *definition == agent.definition
        && *parent == agent.parent.as_deref().map(|p| link_id(p, by_zns))
        && *project_id == agent.project_id
        && *folder == agent.folder
        && *archived == agent.archived
        && *removed == agent.removed
        && *title == agent.title
        && *code == agent.code
        && *subtitle == agent.subtitle
        && *archived_at == agent.archived_at
        && *spawned_by == agent.spawned_by
        && *plan_limit_fallback == agent.plan_limit_fallback
}

/// `file`'s projects and meta as rows.
fn project_and_meta_rows(
    file: &RegistryFile,
    by_zns: &HashMap<&str, AgentId>,
) -> (Vec<ProjectRecord>, RegistryMeta) {
    let projects = file
        .projects
        .iter()
        .enumerate()
        .map(|(index, project)| ProjectRecord {
            id: project.id.clone(),
            folder: project.folder.clone(),
            created_at: project.created_at,
            position: position(index),
            removed: project.removed,
        })
        .collect();
    let meta = RegistryMeta {
        version: file.version,
        active: file.active.as_deref().map(|a| link_id(a, by_zns)),
        prefixes: file.prefixes.to_map(),
        last_numbers: file.last_numbers.to_map(),
    };
    (projects, meta)
}

impl Persisted {
    /// What is stored once `rows` are.
    pub(super) fn of(rows: &Rows) -> Self {
        Self {
            agents: rows
                .agents
                .iter()
                .map(|agent| (agent.agent_id, agent.clone()))
                .collect(),
            projects: rows
                .projects
                .iter()
                .map(|project| (project.id.clone(), encoded(project)))
                .collect(),
            meta: Some(encoded(&rows.meta)),
        }
    }

    /// Remember `rows`, written to the store by someone else (in a batch
    /// with rows of another store), as stored, so the next diff does not
    /// write them again.
    pub(super) fn mark_agents(&mut self, rows: &[AgentRecord]) {
        for row in rows {
            self.agents.insert(row.agent_id, row.clone());
        }
    }

    /// The diff from what is stored to `file`. Apply it, then
    /// [`Self::applied`] it: a failed write leaves `self` as it was, so
    /// the next diff writes it again.
    pub(super) fn diff(&self, file: &RegistryFile) -> RegistryDiff {
        let by_zns = ids_by_zns(file);
        let agents_put = file
            .agents
            .iter()
            .enumerate()
            .filter(|(index, agent)| {
                self.agents
                    .get(&agent.agent_id())
                    .is_none_or(|stored| !row_matches(stored, agent, *index, &by_zns))
            })
            .map(|(index, agent)| agent_row(agent, index, &by_zns))
            .collect();
        let live: HashSet<AgentId> = by_zns.values().copied().collect();
        let agents_del = self
            .agents
            .keys()
            .filter(|id| !live.contains(id))
            .copied()
            .collect();
        let (projects, meta) = project_and_meta_rows(file, &by_zns);
        let live_projects: HashSet<&str> = projects.iter().map(|p| p.id.as_str()).collect();
        let projects_del = self
            .projects
            .keys()
            .filter(|id| !live_projects.contains(id.as_str()))
            .cloned()
            .collect();
        let projects_put = projects
            .into_iter()
            .filter(|project| self.projects.get(&project.id) != Some(&encoded(project)))
            .collect();
        let meta = (self.meta.as_ref() != Some(&encoded(&meta))).then_some(meta);
        RegistryDiff {
            agents_put,
            agents_del,
            projects_put,
            projects_del,
            meta,
        }
    }

    /// Remember `diff` as written.
    pub(super) fn applied(&mut self, diff: RegistryDiff) {
        for id in &diff.agents_del {
            self.agents.remove(id);
        }
        for row in diff.agents_put {
            self.agents.insert(row.agent_id, row);
        }
        for id in &diff.projects_del {
            self.projects.remove(id);
        }
        for project in &diff.projects_put {
            self.projects.insert(project.id.clone(), encoded(project));
        }
        if let Some(meta) = &diff.meta {
            self.meta = Some(encoded(meta));
        }
    }
}

impl AgentRegistry {
    /// Write the rows that changed since the last write, in one batch.
    /// What is remembered as stored moves on only once the batch landed,
    /// so a failed write is retried by the next one.
    pub(super) fn persist(&mut self) -> Result<(), AgentRegistryError> {
        self.persist_with(false)
    }

    /// [`Self::persist`], fsyncing the batch before returning whatever
    /// the store's `sync_writes` setting, for a write another durable step
    /// depends on.
    pub(super) fn persist_durable(&mut self) -> Result<(), AgentRegistryError> {
        self.persist_with(true)
    }

    fn persist_with(&mut self, durable: bool) -> Result<(), AgentRegistryError> {
        let diff = self.persisted.diff(&self.file);
        if diff.is_empty() {
            return Ok(());
        }
        let written = if durable {
            self.store.apply_durable(&diff)
        } else {
            self.store.apply(&diff)
        };
        written.map_err(|source| AgentRegistryError::Save {
            data_dir: self.data_dir.clone(),
            agents: diff.agents_put.len() + diff.agents_del.len(),
            projects: diff.projects_put.len() + diff.projects_del.len(),
            source,
        })?;
        self.persisted.applied(diff);
        Ok(())
    }
}

#[cfg(test)]
#[path = "persist_tests.rs"]
mod tests;
