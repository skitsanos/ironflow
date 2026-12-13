use std::collections::VecDeque;

use async_trait::async_trait;
use tokio::sync::RwLock;

use crate::engine::events::RunEvent;
use crate::storage::event_store::{
    EventStore, deleted_stream, validate_event_run_id, validate_incarnation, validate_publish_event,
};
use crate::storage::{StorageError, StorageResult};

mod fence;
#[cfg(test)]
mod tests;

/// Maximum number of events retained by the default in-memory store across
/// all runs. Persistent backends have their own retention controls.
pub const DEFAULT_MEMORY_EVENT_CAPACITY: usize = 10_000;

/// Maximum retained heap estimate for the default in-memory event store.
///
/// A count limit alone is not a memory bound because event metadata contains
/// caller-provided strings. The store enforces both limits and evicts the
/// oldest entry when either is exceeded.
pub const DEFAULT_MEMORY_EVENT_BYTE_CAPACITY: usize = 64 * 1024 * 1024;

const MIN_MEMORY_EVENT_BYTE_CAPACITY: usize =
    std::mem::size_of::<MemoryEntry>() + crate::storage::MAX_RUN_ID_BYTES;

enum MemoryEntry {
    Event {
        event: RunEvent,
        // The separate admission record can age out first. Keep its guard
        // with each retained event, under the same byte budget (IF-301).
        admitted: Option<Box<str>>,
        retained_bytes: usize,
    },
    /// Stream ownership record: the fence of a deleted run while `admitted`
    /// is `None`, and otherwise the one incarnation that may publish, set
    /// when the state store accepts the run ID.
    Deleted {
        run_id: String,
        admitted: Option<String>,
        retained_bytes: usize,
    },
}

impl MemoryEntry {
    fn retained_bytes(&self) -> usize {
        match self {
            Self::Event { retained_bytes, .. } | Self::Deleted { retained_bytes, .. } => {
                *retained_bytes
            }
        }
    }
}

struct MemoryState {
    entries: VecDeque<MemoryEntry>,
    retained_bytes: usize,
}

pub struct MemoryEventStore {
    capacity: usize,
    byte_capacity: usize,
    state: RwLock<MemoryState>,
}

impl MemoryEventStore {
    #[allow(clippy::expect_used)] // Infallible: the default memory event capacity is positive.
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MEMORY_EVENT_CAPACITY)
            .expect("the default memory event capacity is positive")
    }

    pub fn with_capacity(capacity: usize) -> StorageResult<Self> {
        Self::with_limits(capacity, DEFAULT_MEMORY_EVENT_BYTE_CAPACITY)
    }

    pub fn with_limits(capacity: usize, byte_capacity: usize) -> StorageResult<Self> {
        if capacity == 0 || byte_capacity < MIN_MEMORY_EVENT_BYTE_CAPACITY {
            return Err(StorageError::invalid_input(format_args!(
                "Memory event count must be positive and its byte capacity must be at least {MIN_MEMORY_EVENT_BYTE_CAPACITY}"
            )));
        }
        Ok(Self {
            capacity,
            byte_capacity,
            state: RwLock::new(MemoryState {
                entries: VecDeque::new(),
                retained_bytes: 0,
            }),
        })
    }

    fn evict_to_limits(&self, state: &mut MemoryState) {
        loop {
            let unused_slots = state.entries.capacity().saturating_sub(state.entries.len());
            let unused_bytes = unused_slots.saturating_mul(std::mem::size_of::<MemoryEntry>());
            let exceeds_bytes =
                state.retained_bytes.saturating_add(unused_bytes) > self.byte_capacity;
            if state.entries.len() <= self.capacity && !exceeds_bytes {
                break;
            }
            if exceeds_bytes && unused_slots > 0 {
                let previous_capacity = state.entries.capacity();
                state.entries.shrink_to_fit();
                if state.entries.capacity() < previous_capacity {
                    continue;
                }
            }
            let Some(entry) = state.entries.pop_front() else {
                state.retained_bytes = 0;
                break;
            };
            state.retained_bytes = state.retained_bytes.saturating_sub(entry.retained_bytes());
        }
    }

    async fn publish_scoped(
        &self,
        event: RunEvent,
        incarnation: Option<&str>,
    ) -> StorageResult<()> {
        validate_publish_event(&event)?;
        let mut state = self.state.write().await;
        let ownership = state.ownership(&event.run_id);
        if let Some(expected) = ownership
            && (incarnation.is_none() || expected != incarnation)
        {
            return Err(deleted_stream(&event.run_id));
        }
        if let Some(existing) = state
            .entries
            .iter()
            .filter_map(|entry| match entry {
                MemoryEntry::Event { event, .. } => Some(event),
                MemoryEntry::Deleted { .. } => None,
            })
            .find(|existing| existing.run_id == event.run_id && existing.id == event.id)
        {
            if existing == &event {
                return Ok(());
            }
            return Err(StorageError::conflict(format_args!(
                "Event '{}' already exists with a different payload",
                event.id
            )));
        }
        let admitted = ownership.flatten().map(Box::<str>::from);
        let retained_bytes =
            retained_event_bytes(&event).saturating_add(admitted.as_deref().map_or(0, str::len));
        if retained_bytes > self.byte_capacity {
            return Err(StorageError::invalid_input(format_args!(
                "Event '{}' needs {retained_bytes} retained bytes, above the in-memory limit of {}",
                event.id, self.byte_capacity
            )));
        }
        state.retained_bytes = state.retained_bytes.saturating_add(retained_bytes);
        state.entries.push_back(MemoryEntry::Event {
            event,
            admitted,
            retained_bytes,
        });
        self.evict_to_limits(&mut state);
        Ok(())
    }
}

impl Default for MemoryEventStore {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl EventStore for MemoryEventStore {
    async fn publish(&self, event: RunEvent) -> StorageResult<()> {
        self.publish_scoped(event, None).await
    }

    async fn publish_as(&self, event: RunEvent, incarnation: &str) -> StorageResult<()> {
        validate_incarnation(incarnation)?;
        self.publish_scoped(event, Some(incarnation)).await
    }

    async fn begin_incarnation(&self, run_id: &str, incarnation: &str) -> StorageResult<()> {
        validate_event_run_id(run_id)?;
        validate_incarnation(incarnation)?;
        self.admit(run_id, incarnation).await
    }

    async fn admitted_incarnation(&self, run_id: &str) -> StorageResult<Option<String>> {
        validate_event_run_id(run_id)?;
        Ok(self.state.read().await.admitted(run_id).map(str::to_string))
    }

    async fn delete_run(&self, run_id: &str) -> StorageResult<usize> {
        self.delete(run_id, true, None).await
    }

    async fn delete_incarnation(&self, run_id: &str, incarnation: &str) -> StorageResult<usize> {
        validate_incarnation(incarnation)?;
        self.delete(run_id, true, Some(Some(incarnation))).await
    }

    async fn delete_unadmitted_run(&self, run_id: &str) -> StorageResult<usize> {
        self.delete(run_id, true, Some(None)).await
    }

    async fn delete_orphaned_run(&self, run_id: &str) -> StorageResult<usize> {
        self.delete(run_id, false, None).await
    }

    async fn delete_orphaned_incarnation(
        &self,
        run_id: &str,
        seen: Option<&str>,
    ) -> StorageResult<usize> {
        self.delete(run_id, false, Some(seen)).await
    }

    async fn list_since(
        &self,
        run_id: &str,
        after: Option<&str>,
        limit: usize,
    ) -> StorageResult<Vec<RunEvent>> {
        validate_event_run_id(run_id)?;
        let after = after.filter(|cursor| !cursor.is_empty());
        let state = self.state.read().await;
        let mut run_events = state.entries.iter().filter_map(|entry| match entry {
            MemoryEntry::Event { event, .. } if event.run_id == run_id => Some(event),
            _ => None,
        });
        if let Some(id) = after {
            run_events.find(|event| event.id == id).ok_or_else(|| {
                StorageError::not_found(format_args!(
                    "Event cursor '{id}' not found for run '{run_id}'"
                ))
            })?;
        }

        Ok(run_events.take(limit).cloned().collect())
    }
}

fn retained_event_bytes(event: &RunEvent) -> usize {
    std::mem::size_of::<MemoryEntry>()
        .saturating_add(event.id.capacity())
        .saturating_add(event.run_id.capacity())
        .saturating_add(option_string_capacity(&event.flow_name))
        .saturating_add(option_string_capacity(&event.step))
        .saturating_add(option_string_capacity(&event.node_type))
        .saturating_add(option_string_capacity(&event.error))
        .saturating_add(option_string_capacity(&event.reason))
}

fn option_string_capacity(value: &Option<String>) -> usize {
    value.as_ref().map_or(0, String::capacity)
}
