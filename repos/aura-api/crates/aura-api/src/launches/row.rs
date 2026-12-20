//! A launch to and from aura-db's row: the columns the database checks,
//! and the rest as the JSON body.

use aura_db::{LaunchRow, NewLaunch};
use aura_launch::record::{Body, Launch, Lease};
use aura_launch::store::StoreError;
use aura_launch::wire::{LaunchState, NodeTokenHash, Phase};
use serde::{de::DeserializeOwned, Serialize};

pub(super) fn new_row(launch: &Launch) -> Result<NewLaunch, StoreError> {
    Ok(NewLaunch {
        id: launch.id,
        idempotency_key: launch.key.clone(),
        member: launch.member.clone(),
        install: launch.install.clone(),
        ordinal: ordinal(launch.ordinal)?,
        machine: launch.machine.clone(),
        generation: launch.generation.clone(),
        node_token_hash: launch.node_token_hash.to_hex(),
        phase: launch.phase.as_str().to_owned(),
        state: word(&launch.state)?,
        body: body(&launch.body)?,
        lease_until_ms: launch.lease.as_ref().map(|lease| lease.until_ms),
    })
}

pub(super) fn launch(row: LaunchRow) -> Result<Launch, StoreError> {
    let unreadable = StoreError {
        what: "read a launch record",
    };
    let lease = row.lease_until_ms.map(|until_ms| Lease {
        owner: row.lease_owner.clone().unwrap_or_default(),
        until_ms,
    });
    Ok(Launch {
        id: row.id,
        key: row.idempotency_key,
        member: row.member,
        install: row.install,
        ordinal: u16::try_from(row.ordinal).map_err(|_| unreadable)?,
        machine: row.machine,
        generation: row.generation,
        node_token_hash: NodeTokenHash::parse(&row.node_token_hash).map_err(|_| unreadable)?,
        instance: row.instance,
        phase: parse_word::<Phase>(&row.phase).ok_or(unreadable)?,
        state: parse_word::<LaunchState>(&row.state).ok_or(unreadable)?,
        lease,
        body: serde_json::from_str::<Body>(&row.body).map_err(|_| unreadable)?,
    })
}

pub(super) fn ordinal(ordinal: u16) -> Result<i16, StoreError> {
    i16::try_from(ordinal).map_err(|_| StoreError {
        what: "record an ordinal that large",
    })
}

pub(super) fn body(body: &Body) -> Result<String, StoreError> {
    serde_json::to_string(body).map_err(|_| StoreError {
        what: "write a launch body",
    })
}

/// A unit enum's name on the wire, as the record keeps it.
pub(super) fn word(value: &impl Serialize) -> Result<String, StoreError> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => Ok(text),
        _ => Err(StoreError {
            what: "write a launch state",
        }),
    }
}

fn parse_word<T: DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).ok()
}
