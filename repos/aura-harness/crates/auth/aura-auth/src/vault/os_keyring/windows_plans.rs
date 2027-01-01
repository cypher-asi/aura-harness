//! Windows limits each credential blob to 2560 bytes. Keep ordinary
//! credentials unchanged. For larger plan JSON, write parts into the
//! inactive set, then replace the original entry with a small header.
//! The entire operation runs as one job on the keyring worker.

use super::{Backend, KeyringError};
use std::time::Duration;
use uuid::Uuid;
use zeroize::Zeroizing;

const UNITS: usize = 2560 / 2; // keyring's set_password uses UTF-16
const PREFIX: &str = "aura-plan:v1:";
const MAX_PARTS: usize = 32;

pub(super) struct PlanStore<B>(pub(super) B);

fn is_plan(user: &str) -> bool {
    user.starts_with("chatgpt:") || user.starts_with("claude:") || user.starts_with("grok:")
}

fn part_name(user: &str, bank: usize, index: usize) -> String {
    format!("plan-part:{user}:{bank}:{index}")
}

fn incomplete() -> KeyringError {
    KeyringError::Failed("incomplete Windows plan credential".into())
}

struct Header {
    bank: usize,
    count: usize,
    generation: Uuid,
}

impl Header {
    fn parse(value: &str) -> Result<Option<Self>, KeyringError> {
        let Some(fields) = value.strip_prefix(PREFIX) else {
            return Ok(None); // original, single-entry JSON
        };
        let mut fields = fields.splitn(3, ':');
        let bank = fields
            .next()
            .and_then(|s| s.parse().ok())
            .filter(|&n| n < 2);
        let count = fields
            .next()
            .and_then(|s| s.parse().ok())
            .filter(|n| (1..=MAX_PARTS).contains(n));
        let generation = fields.next().and_then(|s| s.parse().ok());
        Ok(Some(Self {
            bank: bank.ok_or_else(incomplete)?,
            count: count.ok_or_else(incomplete)?,
            generation: generation.ok_or_else(incomplete)?,
        }))
    }

    fn marker(&self) -> String {
        format!("{PREFIX}{}:{}:{}", self.bank, self.count, self.generation)
    }

    // A concurrent reader must never combine parts from different refreshes.
    fn tag(&self, index: usize) -> String {
        format!("{}:{index:02}:", self.generation)
    }
}

// Split only at character boundaries, including for surrogate pairs.
fn parts(secret: &str, capacity: usize) -> Result<Vec<&str>, KeyringError> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut used = 0;
    for (offset, ch) in secret.char_indices() {
        if used + ch.len_utf16() > capacity {
            chunks.push(&secret[start..offset]);
            if chunks.len() >= MAX_PARTS {
                return Err(KeyringError::Failed(
                    "Windows plan credential is too large".into(),
                ));
            }
            start = offset;
            used = 0;
        }
        used += ch.len_utf16();
    }
    chunks.push(&secret[start..]);
    Ok(chunks)
}

impl<B: Backend> PlanStore<B> {
    fn clear_parts(&mut self, user: &str, bank: usize, count: usize) -> Result<(), KeyringError> {
        let mut result = Ok(());
        for i in 0..count {
            result = result.and(self.0.delete(&part_name(user, bank, i)));
        }
        result
    }

    fn write_large(&mut self, user: &str, bank: usize, secret: &str) -> Result<(), KeyringError> {
        let mut header = Header {
            bank,
            count: 0,
            generation: Uuid::new_v4(),
        };
        let chunks = parts(secret, UNITS - header.tag(0).len())?;
        header.count = chunks.len();
        let write = chunks
            .into_iter()
            .enumerate()
            .try_for_each(|(i, chunk)| {
                let part = Zeroizing::new(format!("{}{chunk}", header.tag(i)));
                self.0.save(&part_name(user, bank, i), &part)
            })
            .and_then(|()| self.0.save(user, &header.marker()));
        if write.is_err() {
            self.clear_parts(user, bank, header.count)?;
        }
        write
    }
}

impl<B: Backend> Backend for PlanStore<B> {
    fn read(&mut self, user: &str) -> Result<Option<String>, KeyringError> {
        let Some(value) = self.0.read(user)? else {
            return Ok(None);
        };
        if !is_plan(user) {
            return Ok(Some(value));
        }
        let Some(header) = Header::parse(&value)? else {
            return Ok(Some(value));
        };
        let mut secret = Zeroizing::new(String::new());
        for i in 0..header.count {
            let name = part_name(user, header.bank, i);
            let part = Zeroizing::new(self.0.read(&name)?.ok_or_else(incomplete)?);
            secret.push_str(part.strip_prefix(&header.tag(i)).ok_or_else(incomplete)?);
        }
        Ok(Some(std::mem::take(&mut *secret)))
    }

    fn save(&mut self, user: &str, secret: &str) -> Result<(), KeyringError> {
        if !is_plan(user) {
            return self.0.save(user, secret);
        }
        let previous = match self.0.read(user)? {
            Some(value) => Header::parse(&Zeroizing::new(value))?,
            None => None,
        };
        if secret.encode_utf16().count() <= UNITS {
            self.0.save(user, secret)?;
        } else {
            let bank = previous.as_ref().map_or(0, |old| 1 - old.bank);
            self.write_large(user, bank, secret)?;
        }
        if let Some(old) = previous {
            self.clear_parts(user, old.bank, old.count)?;
        }
        Ok(())
    }

    fn delete(&mut self, user: &str) -> Result<(), KeyringError> {
        if !is_plan(user) {
            return self.0.delete(user);
        }
        // Sweep both bounded sets even if a write was interrupted or the
        // header was lost. Attempt every deletion and report any failure.
        let first = self.clear_parts(user, 0, MAX_PARTS);
        let second = self.clear_parts(user, 1, MAX_PARTS);
        first.and(second).and(self.0.delete(user))
    }

    fn unlock(&mut self, limit: Duration) -> Result<(), KeyringError> {
        self.0.unlock(limit)
    }
}

#[cfg(test)]
mod tests;
