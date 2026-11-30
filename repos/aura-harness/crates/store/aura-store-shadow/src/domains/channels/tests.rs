use super::*;
use aura_store_db::agents::{derive_agent_id, AgentRecord};
use aura_store_db::{
    ChannelStore, MemberRecord, MemberRole, NewChannel, NewPost, PostAuthor, SealCipher,
};
use chrono::DateTime;

fn sealed_store() -> (tempfile::TempDir, Arc<RocksStore>) {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[3; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    (dir, Arc::new(store))
}

fn agent(zns: &str) -> AgentRecord {
    AgentRecord {
        agent_id: derive_agent_id(zns),
        zns_id: zns.to_string(),
        name: zns.to_string(),
        created_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
        position: 0,
        definition: None,
        parent: None,
        project_id: None,
        folder: None,
        archived: false,
        removed: false,
        title: None,
        code: None,
        subtitle: None,
        archived_at: None,
        spawned_by: None,
        plan_limit_fallback: None,
    }
}

fn post(text: &str, at_ms: u64) -> NewPost {
    NewPost {
        author: PostAuthor::User,
        text: text.to_string(),
        mentions: Vec::new(),
        reply_to: None,
        at_ms,
        planner: None,
    }
}

/// A channel `aura` run by `coo` with one post; its store and id.
fn one_channel(store: &RocksStore) -> (ChannelStore, String) {
    let channels = ChannelStore::for_store(store);
    let new = NewChannel {
        slug: "aura".to_string(),
        title: "the aura channel".to_string(),
        ..NewChannel::default()
    };
    let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
    let channel = channels.create(new, &agent("coo"), now).unwrap();
    channels.append_post(&channel.id, post("hello", 1)).unwrap();
    (channels, channel.id)
}

fn count(rows: &[LocalRow], table: Table) -> usize {
    rows.iter().filter(|row| row.table == table).count()
}

#[test]
fn each_family_lands_in_its_table_keyed_as_stored() {
    let (_dir, store) = sealed_store();
    let (_channels, id) = one_channel(&store);
    let rows = Channels::new(Arc::clone(&store)).rows().unwrap();

    let tables: Vec<Table> = rows.iter().map(|row| row.table).collect();
    assert!(tables.windows(2).all(|w| w[0] <= w[1]), "in table order");
    let channel_keys: Vec<&[u8]> = rows
        .iter()
        .filter(|row| row.table == Table::Channels)
        .map(|row| row.key.as_slice())
        .collect();
    assert!(channel_keys.contains(&format!("c/{id}").as_bytes()));
    assert!(channel_keys.contains(&&b"s/aura"[..]));
    let coo = derive_agent_id("coo");
    let member_key = [format!("m/{id}/").as_bytes(), coo.as_bytes()].concat();
    let member = rows.iter().find(|row| row.key == member_key).unwrap();
    assert_eq!(member.table, Table::ChannelMembers);
    let record: MemberRecord = serde_json::from_slice(&member.plain).unwrap();
    assert_eq!(
        (record.agent_id, record.role),
        (coo, MemberRole::Coordinator)
    );
    let reverse = [&b"a/"[..], coo.as_bytes()].concat();
    assert!(rows
        .iter()
        .any(|row| row.table == Table::ChannelMembers && row.key == reverse));
    let posts: Vec<&LocalRow> = rows
        .iter()
        .filter(|row| row.table == Table::ChannelPosts)
        .collect();
    assert_eq!(posts.len(), 1);
    assert!(posts[0].key.starts_with(format!("{id}/").as_bytes()));
    let opened: serde_json::Value = serde_json::from_slice(&posts[0].plain).unwrap();
    assert_eq!(opened["text"], "hello", "bodies are opened, not sealed");
}

#[test]
fn a_new_post_adds_one_row_and_a_removed_member_leaves() {
    let (_dir, store) = sealed_store();
    let (channels, id) = one_channel(&store);
    let domain = Channels::new(Arc::clone(&store));
    let helper = derive_agent_id("helper");
    let member = MemberRecord {
        agent_id: helper,
        role: MemberRole::Agent,
        parent: None,
        joined_at: DateTime::from_timestamp(1_700_000_001, 0).unwrap(),
    };
    channels.add_member(&id, &member).unwrap();
    let before = domain.rows().unwrap();

    channels.append_post(&id, post("second", 2)).unwrap();
    channels.remove_member(&id, &helper).unwrap();
    let after = domain.rows().unwrap();

    let posts = |rows: &[LocalRow]| count(rows, Table::ChannelPosts);
    assert_eq!(posts(&after), posts(&before) + 1);
    let members = |rows: &[LocalRow]| count(rows, Table::ChannelMembers);
    assert_eq!(
        members(&after) + 2,
        members(&before),
        "member and reverse rows"
    );
    assert!(after
        .iter()
        .all(|row| !row.key.ends_with(helper.as_bytes())));
}

#[test]
fn an_empty_store_has_no_rows() {
    let (_dir, store) = sealed_store();
    assert!(Channels::new(store).rows().unwrap().is_empty());
}

#[test]
fn a_secondary_lists_the_same_rows() {
    let (dir, store) = sealed_store();
    let (channels, id) = one_channel(&store);
    channels.set_seen(&id, 5).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();

    let from_primary = Channels::new(Arc::clone(&store)).rows().unwrap();
    let from_secondary = Channels::new(Arc::new(secondary)).rows().unwrap();
    assert!(from_primary.iter().any(|row| row.key.starts_with(b"l/")));
    assert_eq!(from_primary, from_secondary);
}
