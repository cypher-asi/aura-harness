//! Every statement is scoped to its tenant, and holds the only SQL.
use super::*;

/// The words of `sql`, lowercased, without punctuation.
fn words(sql: &str) -> Vec<String> {
    sql.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether `sql` filters or binds `org_id`: `org_id = $n` in its
/// condition, or `org_id` among the columns it inserts.
fn scoped(sql: &str) -> bool {
    let lower = sql.to_lowercase();
    let filtered = lower
        .match_indices("org_id = $")
        .any(|(at, _)| lower[..at].contains("where"));
    let inserted = lower.starts_with("insert into")
        && lower
            .split_once('(')
            .and_then(|(_, rest)| rest.split_once(')'))
            .is_some_and(|(columns, _)| columns.split(',').any(|c| c.trim() == "org_id"));
    filtered || inserted
}

#[test]
fn every_statement_on_a_tenant_table_is_scoped_by_org() {
    let mut unscoped = Vec::new();
    for (name, sql) in ALL {
        let touches = words(sql)
            .iter()
            .any(|w| TENANT_TABLES.contains(&w.as_str()));
        let allowed = UNSCOPED_ALLOWED.iter().any(|(n, _)| n == name);
        if touches && !scoped(sql) && !allowed {
            unscoped.push(*name);
        }
    }
    assert!(
        unscoped.is_empty(),
        "statements on tenant tables without an org_id filter: {unscoped:?}"
    );
}

#[test]
fn the_check_catches_a_statement_without_its_filter() {
    assert!(!scoped("SELECT user_id FROM org_members ORDER BY user_id"));
    assert!(!scoped("UPDATE orgs SET name = $2"));
    assert!(!scoped(
        "INSERT INTO org_members (user_id, role) VALUES ($1, $2)"
    ));
    assert!(scoped(MEMBERS));
    assert!(scoped(INSERT_MEMBER));
}

#[test]
fn every_allowed_exception_is_a_real_statement() {
    for (name, why) in UNSCOPED_ALLOWED {
        assert!(ALL.iter().any(|(n, _)| n == name), "{name}");
        assert!(!why.is_empty());
    }
}

#[test]
fn no_other_source_file_holds_sql() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    let mut dirs = vec![src];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("src") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let in_queries = path
                .parent()
                .is_some_and(|dir| dir.file_name().is_some_and(|n| n == "queries"));
            if path.file_name().is_some_and(|n| n == "queries.rs") || in_queries {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read");
            for keyword in ["\"SELECT ", "\"INSERT ", "\"UPDATE ", "\"DELETE ", "\"SET "] {
                if text.contains(keyword) {
                    found.push(format!("{} has {keyword}", path.display()));
                }
            }
        }
    }
    assert!(found.is_empty(), "SQL outside queries.rs: {found:?}");
}
