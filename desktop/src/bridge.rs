//! Bridge between the UniFFI [`StoreListener`] callback and the GPUI view.
//!
//! The listener can run on any thread: local mutations call it synchronously
//! from the FFI controller, and the sync task calls it from Tokio when a peer's
//! CRDT delta is imported. It therefore only publishes an immutable snapshot
//! plus a monotonic revision; the foreground view polls the revision and wakes
//! GPUI with `cx.notify()` when it changes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use demo_ffi::{GroceryItemRecord, StoreListener};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Latest item snapshot shared between the listener and the GPUI entity.
#[derive(Debug)]
pub struct ItemsState {
    items: Mutex<Vec<GroceryItemRecord>>,
    revision: AtomicU64,
}

impl ItemsState {
    #[must_use]
    pub fn new(items: Vec<GroceryItemRecord>) -> Self {
        Self {
            items: Mutex::new(items),
            revision: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn snapshot(&self) -> Vec<GroceryItemRecord> {
        lock(&self.items).clone()
    }

    fn publish(&self, items: Vec<GroceryItemRecord>) {
        *lock(&self.items) = items;
        self.revision.fetch_add(1, Ordering::SeqCst);
    }
}

/// Real `StoreListener` implementation whose `Arc` is handed to the FFI
/// controller via `set_listener`. The controller keeps it alive for the
/// lifetime of the app; the GPUI view keeps its own clone for polling.
pub struct ItemsListener {
    state: Arc<ItemsState>,
}

impl ItemsListener {
    #[must_use]
    pub fn new(state: Arc<ItemsState>) -> Self {
        Self { state }
    }
}

impl StoreListener for ItemsListener {
    fn on_items_changed(&self, items: Vec<GroceryItemRecord>) {
        self.state.publish(items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, name: &str) -> GroceryItemRecord {
        GroceryItemRecord {
            id: id.to_owned(),
            name: name.to_owned(),
            checked: false,
            order: 0,
        }
    }

    #[test]
    fn listener_publishes_snapshot_and_bumps_revision() {
        let state = Arc::new(ItemsState::new(Vec::new()));
        let listener = ItemsListener::new(Arc::clone(&state));

        assert_eq!(state.revision(), 0);
        listener.on_items_changed(vec![record("milk", "Milk")]);

        assert_eq!(state.revision(), 1);
        assert_eq!(state.snapshot(), vec![record("milk", "Milk")]);

        listener.on_items_changed(Vec::new());
        assert_eq!(state.revision(), 2);
        assert!(state.snapshot().is_empty());
    }
}
