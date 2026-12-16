//! A cloud agent's memories: kernel records on its machine, copied here
//! with the rest of its record, the index here updated in the same copy.

use super::*;
use aura_core_types::memory::MemoryChange;
use aura_core_types::MemoryId;
use aura_exec_tools::memory::MemoryKeeper;

#[tokio::test]
async fn memories_made_on_the_machine_reach_the_hub_with_the_record() {
    let p = placed(CloudConfig::defaults()).await;
    p.write_on_node(1, 1);
    let keeper = aura_engine::memory::KernelMemory::new(aura_engine::memory::MemoryWriter::new(
        Arc::clone(&p.node.store),
        None,
    ));
    let id = MemoryId::generate();
    let add = MemoryChange::Add {
        id,
        text: "Deploys go through staging".into(),
        tags: vec![],
    };
    keeper
        .change(p.agent, add)
        .expect("remembered on the machine");
    let edit = MemoryChange::Edit {
        id,
        text: Some("Deploys go through staging, then prod".into()),
        tags: None,
    };
    keeper.change(p.agent, edit).expect("edited on the machine");

    assert_eq!(p.hub.mirror(p.agent).await.expect("copied"), 3);
    let here = hooks::store(&p.hub)
        .list_memories(p.agent)
        .expect("memories");
    let texts: Vec<&str> = here.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["Deploys go through staging, then prod"]);
    let history = hooks::store(&p.hub)
        .memory_history(p.agent, id)
        .expect("history");
    assert_eq!(history.len(), 2, "its history came too");
}
