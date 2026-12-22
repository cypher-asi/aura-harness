use super::*;
use crate::event_loop::programmed;
use crate::event_loop::titles;
use crate::record_loader::ListRows;

/// What [`AgentHub::send_agent_list`] sends, laid out in one walk of the
/// registry.
pub(in crate::event_loop) struct AgentLists {
    /// The projects, the Agents panel rows and the Archive
    pub(super) commands: [UiCommand; 3],
    /// Rows of the channel members, left out of the Agents panel
    pub(super) members: HashMap<AgentId, AgentSummary>,
}

impl AgentHub {
    /// Re-read the permanent agents, returning files that could not be used.
    pub fn reload_definitions(&self) -> Vec<String> {
        lock(&self.skills).reload();
        lock(&self.definitions).reload()
    }

    /// Rows for the roster (the agents panel's Agents tab), each with its
    /// abbreviation: the LLM agents, then the programmed ones
    /// ([`crate::event_loop::programmed`]). Definitions without one yet
    /// reserve it now, in roster order (see
    /// [`AgentRegistry::reserve_prefixes`]); when that cannot be saved the
    /// roster still shows them, and the next save keeps them. A user's
    /// definition named as a programmed agent is left out.
    pub fn definition_summaries(&self) -> Vec<AgentDefinitionSummary> {
        let mut summaries: Vec<AgentDefinitionSummary> = lock(&self.definitions)
            .all()
            .iter()
            .filter(|d| {
                let reserved = programmed::is_reserved(&d.name);
                if reserved {
                    tracing::warn!(definition = %d.name, "An agent definition has a programmed agent's name; it is left out");
                }
                !reserved
            })
            .map(|d| AgentDefinitionSummary {
                name: d.name.clone(),
                description: d.description.clone(),
                ..AgentDefinitionSummary::default()
            })
            .collect();
        let mut names: Vec<&str> = summaries.iter().map(|s| s.name.as_str()).collect();
        names.extend(programmed::names());
        let mut abbreviations = self.reserve_abbreviations(&names);
        let ours = abbreviations.split_off(summaries.len().min(abbreviations.len()));
        for (summary, abbreviation) in summaries.iter_mut().zip(abbreviations) {
            summary.abbreviation = Some(abbreviation);
        }
        programmed::set_prefixes(&ours);
        summaries.extend(programmed::summaries(&ours));
        summaries
    }

    /// The abbreviations of the definitions `names`, reserved now where
    /// they have none; empty when the registry can't give them.
    fn reserve_abbreviations(&self, names: &[&str]) -> Vec<String> {
        let mut registry = lock(&self.registry);
        registry
            .reserve_prefixes(names)
            .or_else(|error| {
                tracing::warn!(
                    error = %format!("{:#}", anyhow::Error::from(error)),
                    "could not save the permanent agents' abbreviations"
                );
                // Reserved in memory all the same, so asking again
                // reserves nothing new and saves nothing.
                registry.reserve_prefixes(names)
            })
            .unwrap_or_default()
    }

    /// Rows for the Agents panel, without the members of channels that
    /// have no project.
    pub fn agent_summaries(&self) -> Vec<AgentSummary> {
        let registry = lock(&self.registry);
        let running = self.working();
        let mut rows = agent_summaries(
            &registry,
            self.factory.store.as_ref(),
            registry.current().agent_id(),
            &running,
        );
        drop(registry);
        let hidden = lock(&self.hidden_members);
        rows.retain(|row| AgentId::from_hex(&row.id).map_or(true, |id| !hidden.contains(&id)));
        drop(hidden);
        for row in &mut rows {
            if let Ok(agent_id) = AgentId::from_hex(&row.id) {
                self.mark_plan_mode(agent_id, row);
                self.mark_status(agent_id, row);
            }
        }
        rows
    }

    /// Archive spawns from an earlier run of the app that never got to
    /// record anything: the app closed or was killed while a `task` call
    /// was still being dispatched, or while a writer waited for the
    /// workspace (see [`Self::write_slot`]). Nothing was recorded for
    /// them, so there is no prompt or turn to resume; left alone they sit
    /// in the Agents panel with a chat that stays empty forever.
    ///
    /// Only agents a `task` call spawned (`parent` is set) are candidates:
    /// a user-created project or agent legitimately starts with an empty
    /// record before its first message, and is left untouched.
    ///
    /// See [`crate::record_loader::archive_unstarted_spawns`], which this
    /// runs on the hub's registry.
    pub fn archive_unstarted_spawns(&self) -> Vec<AgentId> {
        crate::record_loader::archive_unstarted_spawns(
            &mut lock(&self.registry),
            self.factory.store.as_ref(),
        )
    }

    /// Whether a turn on `agent` titles its chat: one whose prompt someone
    /// `typed` (not a notice or a plan build), while the agent still has a
    /// placeholder name or is an untitled channel member
    /// ([`AgentRegistry::wants_title`]).
    pub(in crate::event_loop) fn titles_turn(&self, agent: AgentId, typed: bool) -> bool {
        typed && lock(&self.registry).wants_title(agent)
    }

    /// Give `agent` the chat title `title` and show it in the Agents panel
    /// right away, unless the agent got a name or title in the meantime.
    /// Returns whether the title was saved.
    pub(in crate::event_loop) async fn apply_title(&self, agent: AgentId, title: &str) -> bool {
        let applied = {
            let mut registry = lock(&self.registry);
            let wanted = registry.wants_title(agent);
            wanted
                && match registry.set_title(agent, title) {
                    Ok(()) => true,
                    Err(e) => {
                        warn!(%agent, error = %e, "Could not save the chat title");
                        false
                    }
                }
        };
        if applied {
            self.send_agent_list().await;
        }
        applied
    }

    /// Name `agent` after its subtask, `subtitle`, and show it in the
    /// Agents panel right away, unless it was named meanwhile or is no
    /// spawned instance.
    pub(in crate::event_loop) async fn apply_subtitle(&self, agent: AgentId, subtitle: &str) {
        if self.set_subtitle_if_needed(agent, subtitle) {
            self.send_agent_list().await;
        }
    }

    /// Save `subtitle` for `agent` when it still needs one. Returns whether
    /// it was saved.
    pub(super) fn set_subtitle_if_needed(&self, agent: AgentId, subtitle: &str) -> bool {
        let mut registry = lock(&self.registry);
        let wanted = registry
            .find(agent)
            .is_some_and(crate::agent_registry::RegisteredAgent::needs_subtitle);
        wanted
            && match registry.set_subtitle(agent, subtitle) {
                Ok(()) => true,
                Err(e) => {
                    warn!(%agent, error = %e, "Could not save the subtask's subtitle");
                    false
                }
            }
    }

    /// Name the subtask `child` was spawned for with `prompt`: at once
    /// with the description the `task` call gave, else by the title model
    /// in the background, through the child's `kernel` with `config`'s
    /// credentials, or at once from the prompt under a benchmark's run,
    /// whose agents are named without model calls. The same model writes
    /// a subject for the INBOX `thread` the task opens, when it opens one
    /// and mail is collected.
    pub(super) async fn name_subtask(
        self: &Arc<Self>,
        request: &SubagentDispatchRequest,
        child: AgentId,
        kernel: &Arc<Kernel>,
        config: &AgentLoopConfig,
        prompt: &str,
        thread: Option<String>,
    ) {
        let in_bench = self.in_bench(request.parent_agent_id);
        let described = titles::described_subtitle(request.description.as_deref());
        match &described {
            Some(subtitle) => self.apply_subtitle(child, subtitle).await,
            None if in_bench => {
                self.apply_subtitle(child, &titles::bench_subtitle(prompt))
                    .await;
            }
            None => {}
        }
        if in_bench {
            return;
        }
        let classifier = lock(&self.base).gate.classifier.clone();
        if described.is_none() {
            titles::spawn_subtitle(
                Arc::clone(self),
                child,
                aura_agent::KernelModelGateway::new(Arc::clone(kernel)),
                config.clone(),
                titles::title_model(classifier.clone()),
                prompt.to_string(),
            );
        }
        if let Some(thread) = thread.filter(|_| self.mail_open()) {
            titles::spawn_subject(
                self.commands.clone(),
                thread,
                aura_agent::KernelModelGateway::new(Arc::clone(kernel)),
                config.clone(),
                titles::title_model(classifier),
                prompt.to_string(),
            );
        }
    }

    /// The projects, the Agents panel rows and the Archive, in the order
    /// the UI takes them: the projects first, so one with every agent
    /// archived is known when the rows arrive.
    ///
    /// The registry is held only while the rows are laid out; the store is
    /// read after it is released, so the event loop and the spawns don't
    /// wait on the reads.
    pub(super) fn agent_lists_with_active(&self) -> AgentLists {
        self.agent_lists_marking(None)
    }

    /// [`Self::agent_lists_with_active`] with `active` marked as the open
    /// agent, or the registry's when `None`.
    pub(super) fn agent_lists_marking(&self, active: Option<AgentId>) -> AgentLists {
        let mut rows = self.list_rows(active, ListRows::build);
        self.fill_rows(&mut rows);
        // After the rows are complete, so the members' copies carry the
        // same activity and mode. The member set is copied out so the two
        // sets are never locked together.
        let members = lock(&self.channel_members).clone();
        rows.split_members(&members, &lock(&self.hidden_members));
        let members = std::mem::take(&mut rows.members).into_iter().collect();
        AgentLists {
            commands: rows.into_commands(),
            members,
        }
    }

    fn list_rows(
        &self,
        active: Option<AgentId>,
        build: impl FnOnce(&AgentRegistry, &HashSet<AgentId>, AgentId) -> ListRows,
    ) -> ListRows {
        let running = self.working();

        let registry = lock(&self.registry);
        self.processes.name_agents(
            registry
                .agents()
                .iter()
                .map(|agent| (agent.agent_id(), agent.display_name())),
        );
        let active = active.unwrap_or_else(|| registry.current().agent_id());
        build(&registry, &running, active)
    }

    fn fill_rows(&self, rows: &mut ListRows) {
        rows.read_activity(self.factory.store.as_ref(), &mut lock(&self.last_active));
        for (agent_id, row) in rows.listed.iter_mut().chain(rows.archived.iter_mut()) {
            self.mark_plan_mode(*agent_id, row);
            self.mark_status(*agent_id, row);
        }
    }

    /// Only channels need these rows. Keep the whole tree walk for depth
    /// and comparison ancestry, but do not read records or status for rows
    /// we will discard. Match `split_members`: hidden takes precedence for
    /// listed agents only. Never hold both membership locks together.
    pub(crate) fn member_rows(&self) -> HashMap<AgentId, AgentSummary> {
        let mut rows = self.list_rows(None, ListRows::agents);
        let members = lock(&self.channel_members).clone();
        {
            let hidden = lock(&self.hidden_members);
            rows.listed
                .retain(|(id, _)| members.contains(id) || hidden.contains(id));
        }
        rows.archived.retain(|(id, _)| members.contains(id));
        self.fill_rows(&mut rows);
        rows.listed.into_iter().chain(rows.archived).collect()
    }

    #[cfg(test)]
    pub(in crate::event_loop) fn full_list_members(&self) -> HashMap<AgentId, AgentSummary> {
        self.agent_lists_with_active().members
    }

    /// Where the UI's commands go.
    pub(crate) fn commands(&self) -> &mpsc::Sender<UiCommand> {
        &self.commands
    }

    /// Mark `row`, the Agents panel or Archive row of `agent_id`, when the
    /// agent is in plan mode. Archived agents can be opened and run turns
    /// too, so their rows are marked as well.
    pub(super) fn mark_plan_mode(&self, agent_id: AgentId, row: &mut AgentSummary) {
        row.plan_mode = self.mode_of(agent_id) == PermissionMode::Plan;
    }

    /// The projects, the Agents panel rows and the Archive, in the order
    /// the UI takes them: the projects first, so one with every agent
    /// archived is known when the rows arrive.
    pub fn agent_lists(&self) -> [UiCommand; 3] {
        self.agent_lists_with_active().commands
    }

    /// Send the projects, the Agents panel rows, and the Archive to the UI, then the channels, whose member rows show
    /// the same names and activity.
    ///
    /// Paced ([`super::super::pacing`]): asked again within the interval,
    /// the lists go once it is over, as they are then.
    pub async fn send_agent_list(&self) {
        if self.loop_work.lists.ask() {
            self.send_agent_list_now().await;
        }
    }

    /// [`Self::send_agent_list`] at once.
    pub(crate) async fn send_agent_list_now(&self) {
        self.send_lists(self.agent_lists_with_active()).await;
    }

    /// The lists for a switch to `active`, which they mark open, built on
    /// a blocking thread: with hundreds of agents they take a while, and
    /// the switch reads the agent's record meanwhile. `None` if building
    /// them failed.
    pub(in crate::event_loop) async fn lists_for_switch(
        self: &Arc<Self>,
        active: AgentId,
    ) -> Option<AgentLists> {
        let hub = Arc::clone(self);
        tokio::task::spawn_blocking(move || hub.agent_lists_marking(Some(active)))
            .await
            .inspect_err(|e| warn!(error = %e, "Could not build the agent lists"))
            .ok()
    }

    /// Send `lists`, built for a switch, and the channels. Not the active
    /// agent: the switch sends it, and sent again, the UI would put it on
    /// screen a second time, asking again for the LOG, GRAPH and BENCH it
    /// shows.
    pub(in crate::event_loop) async fn send_switch_lists(&self, lists: AgentLists) {
        self.send_lists(lists).await;
    }

    /// The lists again after records changed off the event loop (entries
    /// copied from a cloud machine), leaving the agent on screen as is.
    /// They are built on a blocking thread, as for a switch.
    pub(crate) async fn refresh_agent_list(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        let lists = tokio::task::spawn_blocking(move || hub.agent_lists_with_active()).await;
        match lists {
            Ok(lists) => self.send_lists(lists).await,
            Err(e) => warn!(error = %e, "Could not build the agent lists"),
        }
    }

    /// A snapshot can outlive a switch while waiting for the UI. Only
    /// activation itself may send `SetActiveAgent`: replaying the old ID
    /// here would navigate back and could acknowledge a later switch.
    async fn send_lists(&self, lists: AgentLists) {
        for list in lists.commands {
            let _ = self.commands.send(list).await;
        }
        crate::event_loop::channels::send_channels_with(self, lists.members, false).await;
    }
}
