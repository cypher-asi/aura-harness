//! Recover a partial checkpoint from its own call ledger. Never add a replay
//! total to the checkpoint or replace it with an incomplete scan.

use super::hud::{call_session_usage, call_stats};
use crate::record_loader::model_call;
use crate::session_checkpoint::{SessionCheckpoint, SessionUsage};
use aura_core_types::{AgentId, TransactionType};
use aura_store_record::ReadStore;

pub(crate) fn recover(store: &dyn ReadStore, agent: AgentId, checkpoint: &mut SessionCheckpoint) {
    let saved = &mut checkpoint.usage;
    if saved.unpriced_calls == 0 {
        return;
    }
    let mut rebuilt = SessionUsage::default();
    let mut seq = checkpoint.record_seq;
    'session: while seq > 0 {
        let Ok(entries) = store.scan_record_descending(agent, seq, 128) else {
            return;
        };
        if entries.is_empty() {
            break;
        }
        for entry in entries {
            if entry.seq != seq {
                return;
            }
            seq = seq.saturating_sub(1);
            if entry.tx.ts_ms < checkpoint.started_ms
                || entry.tx.tx_type == TransactionType::SessionStart
            {
                break 'session;
            }
            if let Some(call) = model_call(&entry.tx) {
                rebuilt.add(&call_session_usage(&call_stats(&call, None)));
                if rebuilt.calls > saved.calls {
                    return;
                }
            }
        }
    }
    // Child calls, archived turns or dropped notices can leave a different
    // ledger. Keep the existing subtotal unless all saved usage reconciles.
    if rebuilt.calls == saved.calls
        && rebuilt.input_tokens == saved.input_tokens
        && rebuilt.cache_read_tokens == saved.cache_read_tokens
        && rebuilt.cache_write_tokens == saved.cache_write_tokens
        && rebuilt.output_tokens == saved.output_tokens
        && rebuilt.unpriced_calls < saved.unpriced_calls
        && rebuilt.cost_usd >= saved.cost_usd
    {
        saved.cost_usd = rebuilt.cost_usd;
        saved.priced = rebuilt.priced;
        saved.unpriced_calls = rebuilt.unpriced_calls;
    }
}
