//! [`ReadStore`] for [`PgReads`]: every method is the local store's but
//! `scan_record`, including the ones with defaults, so the local store's
//! own versions of those are kept.

use super::PgReads;
use aura_core_types::memory::{Memory, MemoryBook, MemoryPayload};
use aura_core_types::{
    AgentId, AgentStatus, ContextHash, MemoryId, RecordEntry, RuntimeCapabilityInstall,
    Transaction, UserToolDefaults,
};
use aura_store_record::{DequeueToken, ReadStore, StoreError};

impl ReadStore for PgReads {
    fn enqueue_tx(&self, tx: &Transaction) -> Result<(), StoreError> {
        self.local.enqueue_tx(tx)
    }

    fn dequeue_tx(
        &self,
        agent_id: AgentId,
    ) -> Result<Option<(DequeueToken, Transaction)>, StoreError> {
        self.local.dequeue_tx(agent_id)
    }

    fn get_head_seq(&self, agent_id: AgentId) -> Result<u64, StoreError> {
        self.local.get_head_seq(agent_id)
    }

    fn scan_record(
        &self,
        agent_id: AgentId,
        from_seq: u64,
        limit: usize,
    ) -> Result<Vec<RecordEntry>, StoreError> {
        self.scan(agent_id, from_seq, limit)
    }

    fn scan_context_hashes(
        &self,
        agent_id: AgentId,
        from_seq: u64,
        limit: usize,
    ) -> Result<Vec<(u64, ContextHash)>, StoreError> {
        self.local.scan_context_hashes(agent_id, from_seq, limit)
    }

    fn scan_record_descending(
        &self,
        agent_id: AgentId,
        from_seq: u64,
        limit: usize,
    ) -> Result<Vec<RecordEntry>, StoreError> {
        self.local.scan_record_descending(agent_id, from_seq, limit)
    }

    fn get_record_entry(&self, agent_id: AgentId, seq: u64) -> Result<RecordEntry, StoreError> {
        self.local.get_record_entry(agent_id, seq)
    }

    fn get_agent_status(&self, agent_id: AgentId) -> Result<AgentStatus, StoreError> {
        self.local.get_agent_status(agent_id)
    }

    fn get_runtime_capabilities(
        &self,
        agent_id: AgentId,
    ) -> Result<Option<RuntimeCapabilityInstall>, StoreError> {
        self.local.get_runtime_capabilities(agent_id)
    }

    fn set_agent_status(&self, agent_id: AgentId, status: AgentStatus) -> Result<(), StoreError> {
        self.local.set_agent_status(agent_id, status)
    }

    fn has_pending_tx(&self, agent_id: AgentId) -> Result<bool, StoreError> {
        self.local.has_pending_tx(agent_id)
    }

    fn get_inbox_depth(&self, agent_id: AgentId) -> Result<u64, StoreError> {
        self.local.get_inbox_depth(agent_id)
    }

    fn get_user_tool_defaults(
        &self,
        user_id: &str,
    ) -> Result<Option<UserToolDefaults>, StoreError> {
        self.local.get_user_tool_defaults(user_id)
    }

    fn put_user_tool_defaults(
        &self,
        user_id: &str,
        defaults: &UserToolDefaults,
    ) -> Result<(), StoreError> {
        self.local.put_user_tool_defaults(user_id, defaults)
    }

    fn delete_user_tool_defaults(&self, user_id: &str) -> Result<(), StoreError> {
        self.local.delete_user_tool_defaults(user_id)
    }

    fn try_claim_agent_processing(&self, agent_id: AgentId) -> Result<bool, StoreError> {
        self.local.try_claim_agent_processing(agent_id)
    }

    fn release_agent_processing(&self, agent_id: AgentId) -> Result<(), StoreError> {
        self.local.release_agent_processing(agent_id)
    }

    fn is_agent_processing(&self, agent_id: AgentId) -> Result<bool, StoreError> {
        self.local.is_agent_processing(agent_id)
    }

    fn turn_refusal(&self, agent_id: AgentId) -> Option<String> {
        self.local.turn_refusal(agent_id)
    }

    fn memory_book(&self, agent_id: AgentId) -> Result<MemoryBook, StoreError> {
        self.local.memory_book(agent_id)
    }

    fn list_memories(&self, agent_id: AgentId) -> Result<Vec<Memory>, StoreError> {
        self.local.list_memories(agent_id)
    }

    fn memory_history(
        &self,
        agent_id: AgentId,
        id: MemoryId,
    ) -> Result<Vec<(u64, MemoryPayload)>, StoreError> {
        self.local.memory_history(agent_id, id)
    }
}
