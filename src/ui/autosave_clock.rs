//! Pending native submissions only. Completion/cleanliness belongs to `AppState`.
use crate::document::Document;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const QUIET: Duration = Duration::from_millis(100);
const MAX_WAIT: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct SaveKey {
    id: u64,
    identity: u64,
}

impl From<&Document> for SaveKey {
    fn from(doc: &Document) -> Self {
        Self {
            id: doc.id,
            identity: doc.identity_revision,
        }
    }
}

struct Pending {
    key: SaveKey,
    revision: u64,
    limit: Instant,
    // A failed preparation stays dormant until a new edit or explicit retry.
    due: Option<Instant>,
}

#[derive(Default)]
pub(super) struct AutosaveClock(HashMap<u64, Pending>);

impl AutosaveClock {
    pub(super) fn edited(&mut self, key: SaveKey, revision: u64, now: Instant) {
        let entry = self.0.entry(key.id).or_insert_with(|| Pending {
            key,
            revision,
            limit: now + MAX_WAIT,
            due: None,
        });
        if entry.key != key || entry.due.is_none() {
            entry.limit = now + MAX_WAIT;
        }
        entry.key = key;
        entry.revision = revision;
        entry.due = Some(entry.limit.min(now + QUIET));
    }

    pub(super) fn next_due(&self) -> Option<Instant> {
        self.0.values().filter_map(|entry| entry.due).min()
    }

    pub(super) fn retain_live(&mut self, documents: &[Document]) {
        self.0.retain(|_, entry| {
            documents
                .iter()
                .any(|doc| doc.dirty && SaveKey::from(doc) == entry.key)
        });
    }

    /// `None` is an explicit flush; deadlines must not restrict it.
    pub(super) fn begin_attempt(&mut self, key: SaveKey, at: Option<Instant>) -> bool {
        if let Some(entry) = self.0.get_mut(&key.id).filter(|e| e.key == key)
            && at.is_none_or(|now| entry.due.is_some_and(|due| due <= now))
        {
            entry.due = None;
            return true;
        }
        at.is_none()
    }

    pub(super) fn ticket(&self, id: u64, revision: u64) -> Option<(SaveKey, u64)> {
        self.0
            .get(&id)
            .filter(|e| e.revision <= revision)
            .map(|e| (e.key, revision))
    }

    pub(super) fn admitted(&mut self, key: SaveKey, revision: u64) {
        if self
            .0
            .get(&key.id)
            .is_some_and(|e| e.key == key && e.revision <= revision)
        {
            self.0.remove(&key.id);
        }
    }
}
