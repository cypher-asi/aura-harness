use super::*;
use std::collections::HashMap;

const USER: &str = "chatgpt:test";

#[derive(Default)]
struct Store {
    entries: HashMap<String, String>,
    fail: Option<String>,
}

impl Backend for Store {
    fn read(&mut self, user: &str) -> Result<Option<String>, KeyringError> {
        Ok(self.entries.get(user).cloned())
    }

    fn save(&mut self, user: &str, secret: &str) -> Result<(), KeyringError> {
        if self.fail.as_deref() == Some(user) || secret.encode_utf16().count() > UNITS {
            return Err(KeyringError::Failed("write failed".into()));
        }
        self.entries.insert(user.into(), secret.into());
        Ok(())
    }

    fn delete(&mut self, user: &str) -> Result<(), KeyringError> {
        if self.fail.as_deref() == Some(user) {
            return Err(KeyringError::Failed("delete failed".into()));
        }
        self.entries.remove(user);
        Ok(())
    }

    fn unlock(&mut self, _: Duration) -> Result<(), KeyringError> {
        Ok(())
    }
}

#[test]
fn windows_plan_round_trip_at_the_limit_and_across_refreshes() {
    let mut store = PlanStore(Store::default());
    let small = "x".repeat(UNITS);
    store.save(USER, &small).unwrap();
    assert_eq!(store.0.entries[USER], small);
    for value in [format!("{small}y"), "🌘".repeat(3000), "z".repeat(4000)] {
        store.save(USER, &value).unwrap();
        assert_eq!(store.read(USER).unwrap().unwrap(), value);
        let header = Header::parse(&store.0.entries[USER]).unwrap().unwrap();
        assert_eq!(store.0.entries.len(), header.count + 1);
    }
    store.save(USER, &small).unwrap();
    assert_eq!(store.read(USER).unwrap().unwrap(), small);
    assert_eq!(store.0.entries.len(), 1);
    assert!(store.save("other", &"x".repeat(UNITS + 1)).is_err());
}

#[test]
fn failed_part_or_header_write_preserves_original_and_removes_staging() {
    let mut store = PlanStore(Store::default());
    store.save(USER, &"a".repeat(3000)).unwrap();
    let before = store.0.entries.clone();
    for key in [part_name(USER, 1, 1), USER.to_owned()] {
        store.0.fail = Some(key);
        assert!(store.save(USER, &"b".repeat(6000)).is_err());
        assert_eq!(store.0.entries, before);
    }
    assert!(store.save(USER, &"x".repeat(UNITS * MAX_PARTS)).is_err());
    assert_eq!(store.0.entries, before);
}

#[test]
fn incomplete_or_mixed_credentials_fail_closed_and_unlink_is_retryable() {
    let mut store = PlanStore(Store::default());
    let other = "claude:second";
    let large = "c".repeat(4100);
    store.save(USER, &large).unwrap();
    store.save(other, &large).unwrap();
    let key = part_name(USER, 0, 0);
    store.0.delete(&key).unwrap();
    assert!(store.read(USER).is_err());
    let unrelated = store.0.entries[&part_name(other, 0, 0)].clone();
    store.0.save(&key, &unrelated).unwrap();
    assert!(store.read(USER).is_err());
    store.0.save(USER, "aura-plan:v1:0:999999:invalid").unwrap();
    assert!(store.read(USER).is_err());
    store.0.save(&part_name(USER, 1, 2), "orphan").unwrap();
    store.0.fail = Some(key.clone());
    assert!(store.delete(USER).is_err());
    assert!(store.0.entries.contains_key(&key));
    assert!(!store.0.entries.contains_key(&part_name(USER, 1, 2)));
    store.0.fail = None;
    store.delete(USER).unwrap();
    assert_eq!(store.read(other).unwrap().unwrap(), large);
    store.delete(other).unwrap();
    assert!(store.0.entries.is_empty());
}
