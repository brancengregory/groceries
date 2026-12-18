//! Loro CRDT adapter for [`ports::GroceryStore`].
//!
//! The document keeps a `LoroMovableList` of item ids for deterministic
//! drag-and-drop ordering and a `LoroMap` of nested item maps for item fields.
//! All Loro types stay private to this module; callers only see the port types.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use domain::{DomainError, GroceryCommand, GroceryItem};
use loro::{
    Container, ExportMode, LoroDoc, LoroMap, LoroMovableList, LoroValue, ValueOrContainer,
    VersionVector,
};
use ports::{
    ChangeListener, CrdtDelta, CrdtSnapshot, DeltaBatch, GroceryStore, StoreError,
    SubscriptionId, VersionVector as PortVersionVector,
};

const ORDER_KEY: &str = "item_ids";
const FIELDS_KEY: &str = "items";
const NAME_KEY: &str = "name";
const CHECKED_KEY: &str = "checked";

struct Inner {
    doc: LoroDoc,
    listeners: BTreeMap<SubscriptionId, ChangeListener>,
    next_subscription: SubscriptionId,
}

/// A local-first grocery store backed by a Loro CRDT document.
pub struct LoroGroceryStore {
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for LoroGroceryStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("LoroGroceryStore").finish_non_exhaustive()
    }
}

impl Default for LoroGroceryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl LoroGroceryStore {
    /// Creates an empty replica with a fresh peer id.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                doc: LoroDoc::new(),
                listeners: BTreeMap::new(),
                next_subscription: 1,
            }),
        }
    }

    /// Writes a snapshot of this replica to `path` with an atomic rename.
    pub fn save_to_path(&self, path: impl AsRef<Path>) -> Result<(), StoreError> {
        let path = path.as_ref();
        let snapshot = self.export_snapshot()?;

        if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|error| {
                StoreError::Backend(format!(
                    "failed to create snapshot directory {}: {error}",
                    parent.display()
                ))
            })?;
        }

        let temporary = temporary_path(path);
        if let Err(error) = std::fs::write(&temporary, snapshot.as_bytes()) {
            let _ = std::fs::remove_file(&temporary);
            return Err(StoreError::Backend(format!(
                "failed to write snapshot {}: {error}",
                temporary.display()
            )));
        }
        if let Err(error) = std::fs::rename(&temporary, path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(StoreError::Backend(format!(
                "failed to replace snapshot {}: {error}",
                path.display()
            )));
        }
        Ok(())
    }

    /// Loads a replica from a snapshot file written by [`Self::save_to_path`].
    pub fn load_from_path(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|error| {
            StoreError::Backend(format!("failed to read snapshot {}: {error}", path.display()))
        })?;
        let store = Self::new();
        store.import_snapshot(&CrdtSnapshot::new(bytes))?;
        Ok(store)
    }

    fn lock(&self) -> Result<MutexGuard<'_, Inner>, StoreError> {
        self.inner
            .lock()
            .map_err(|_| StoreError::Backend("store lock poisoned".to_owned()))
    }

    fn clone_listeners(inner: &Inner) -> Vec<ChangeListener> {
        inner.listeners.values().cloned().collect()
    }
}

impl GroceryStore for LoroGroceryStore {
    fn apply(&self, command: GroceryCommand) -> Result<(), StoreError> {
        let listeners = match command {
            GroceryCommand::Add { id, name } => {
                let item = GroceryItem::new(id, name, 0)?;
                let guard = self.lock()?;
                let list = guard.doc.get_movable_list(ORDER_KEY);
                let fields = guard.doc.get_map(FIELDS_KEY);
                if find_item_position(&list, &item.id).is_some()
                    || fields.get(&item.id).is_some()
                {
                    return Err(StoreError::Domain(DomainError::DuplicateItem(item.id)));
                }
                list.push(item.id.clone()).map_err(backend)?;
                let item_fields = fields.ensure_mergeable_map(&item.id).map_err(backend)?;
                item_fields.insert(NAME_KEY, item.name).map_err(backend)?;
                item_fields.insert(CHECKED_KEY, item.checked).map_err(backend)?;
                guard.doc.commit();
                Self::clone_listeners(&guard)
            }
            GroceryCommand::ToggleChecked { id } => {
                let guard = self.lock()?;
                let list = guard.doc.get_movable_list(ORDER_KEY);
                if find_item_position(&list, &id).is_none() {
                    return Err(StoreError::Domain(DomainError::ItemNotFound(id)));
                }
                let fields = guard.doc.get_map(FIELDS_KEY);
                let item_fields =
                    item_fields_map(&fields, &id).ok_or_else(|| {
                        StoreError::Domain(DomainError::ItemNotFound(id.clone()))
                    })?;
                let checked = match item_fields.get(CHECKED_KEY) {
                    Some(ValueOrContainer::Value(LoroValue::Bool(value))) => value,
                    _ => false,
                };
                item_fields
                    .insert(CHECKED_KEY, !checked)
                    .map_err(backend)?;
                guard.doc.commit();
                Self::clone_listeners(&guard)
            }
            GroceryCommand::Move { id, to_index } => {
                let guard = self.lock()?;
                let list = guard.doc.get_movable_list(ORDER_KEY);
                let from_index = find_item_position(&list, &id)
                    .ok_or(StoreError::Domain(DomainError::ItemNotFound(id)))?;
                let len = list.len();
                let target = usize::try_from(to_index)
                    .ok()
                    .filter(|&index| index < len)
                    .ok_or_else(|| {
                        let len_u32 = u32::try_from(len).unwrap_or(u32::MAX);
                        StoreError::Domain(DomainError::MoveOutOfBounds {
                            index: to_index,
                            len: len_u32,
                        })
                    })?;
                list.mov(from_index, target).map_err(backend)?;
                guard.doc.commit();
                Self::clone_listeners(&guard)
            }
            GroceryCommand::Remove { id } => {
                let guard = self.lock()?;
                let list = guard.doc.get_movable_list(ORDER_KEY);
                let position = find_item_position(&list, &id)
                    .ok_or_else(|| StoreError::Domain(DomainError::ItemNotFound(id.clone())))?;
                list.delete(position, 1).map_err(backend)?;
                let fields = guard.doc.get_map(FIELDS_KEY);
                fields.delete(&id).map_err(backend)?;
                guard.doc.commit();
                Self::clone_listeners(&guard)
            }
        };

        for listener in listeners {
            listener();
        }
        Ok(())
    }

    fn list_items(&self) -> Result<Vec<GroceryItem>, StoreError> {
        let guard = self.lock()?;
        let list = guard.doc.get_movable_list(ORDER_KEY);
        let fields = guard.doc.get_map(FIELDS_KEY);
        let mut items = Vec::new();
        let mut seen = HashSet::new();

        for value in list.to_vec() {
            let LoroValue::String(id_value) = value else {
                continue;
            };
            let id = id_value.as_ref().to_owned();
            if !seen.insert(id.clone()) {
                continue;
            }
            let Some(item_fields) = item_fields_map(&fields, &id) else {
                continue;
            };
            let deep_value = item_fields.get_deep_value();
            let Some(LoroValue::String(name_value)) = deep_value.get_by_key(NAME_KEY) else {
                continue;
            };
            let checked = matches!(
                deep_value.get_by_key(CHECKED_KEY),
                Some(LoroValue::Bool(true))
            );
            let order = u32::try_from(items.len()).unwrap_or(u32::MAX);
            items.push(GroceryItem {
                id,
                name: name_value.as_ref().to_owned(),
                checked,
                order,
            });
        }

        Ok(items)
    }

    fn export_snapshot(&self) -> Result<CrdtSnapshot, StoreError> {
        let guard = self.lock()?;
        let bytes = guard
            .doc
            .export(ExportMode::Snapshot)
            .map_err(|error| StoreError::Encoding(error.to_string()))?;
        Ok(CrdtSnapshot::new(bytes))
    }

    fn import_snapshot(&self, snapshot: &CrdtSnapshot) -> Result<(), StoreError> {
        let listeners = {
            let guard = self.lock()?;
            let before = guard.doc.oplog_vv();
            guard
                .doc
                .import(snapshot.as_bytes())
                .map_err(|error| StoreError::Decoding(error.to_string()))?;
            let after = guard.doc.oplog_vv();
            if before == after {
                Vec::new()
            } else {
                Self::clone_listeners(&guard)
            }
        };

        for listener in listeners {
            listener();
        }
        Ok(())
    }

    fn export_delta(
        &self,
        since: Option<&PortVersionVector>,
    ) -> Result<DeltaBatch, StoreError> {
        let guard = self.lock()?;
        let mode = match since {
            Some(since) => {
                let version = VersionVector::decode(since.as_bytes())
                    .map_err(|error| StoreError::Decoding(error.to_string()))?;
                ExportMode::updates_owned(version)
            }
            None => ExportMode::all_updates(),
        };
        let bytes = guard
            .doc
            .export(mode)
            .map_err(|error| StoreError::Encoding(error.to_string()))?;
        let version = PortVersionVector::new(guard.doc.oplog_vv().encode());
        Ok(DeltaBatch {
            delta: CrdtDelta::new(bytes),
            version,
        })
    }

    fn import_delta(&self, delta: &CrdtDelta) -> Result<PortVersionVector, StoreError> {
        let (version, listeners) = {
            let guard = self.lock()?;
            let before = guard.doc.oplog_vv();
            guard
                .doc
                .import(delta.as_bytes())
                .map_err(|error| StoreError::Decoding(error.to_string()))?;
            let after = guard.doc.oplog_vv();
            let listeners = if before == after {
                Vec::new()
            } else {
                Self::clone_listeners(&guard)
            };
            (after.encode(), listeners)
        };

        for listener in listeners {
            listener();
        }
        Ok(PortVersionVector::new(version))
    }

    fn subscribe(&self, listener: ChangeListener) -> Result<SubscriptionId, StoreError> {
        let mut guard = self.lock()?;
        let id = guard.next_subscription;
        guard.next_subscription = id
            .checked_add(1)
            .ok_or_else(|| StoreError::Backend("subscription id overflow".to_owned()))?;
        guard.listeners.insert(id, listener);
        Ok(id)
    }

    fn unsubscribe(&self, subscription: SubscriptionId) -> Result<(), StoreError> {
        let mut guard = self.lock()?;
        guard
            .listeners
            .remove(&subscription)
            .map(|_| ())
            .ok_or(StoreError::UnknownSubscription(subscription))
    }
}

fn backend(error: impl fmt::Display) -> StoreError {
    StoreError::Backend(error.to_string())
}

fn find_item_position(list: &LoroMovableList, id: &str) -> Option<usize> {
    list.to_vec().iter().position(|value| {
        matches!(value, LoroValue::String(stored) if stored.as_ref() == id)
    })
}

fn item_fields_map(fields: &LoroMap, id: &str) -> Option<LoroMap> {
    match fields.get(id) {
        Some(ValueOrContainer::Container(Container::Map(map))) => Some(map),
        _ => None,
    }
}

fn temporary_path(path: &Path) -> PathBuf {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let mut name = OsString::from(path.as_os_str());
    name.push(format!(".{}.{sequence}.tmp", std::process::id()));
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Weak};

    use ports::{CrdtDelta, CrdtSnapshot, DeltaBatch, GroceryStore, StoreError, VersionVector};

    use super::*;

    fn add(store: &LoroGroceryStore, id: &str, name: &str) {
        store
            .apply(GroceryCommand::Add {
                id: id.to_owned(),
                name: name.to_owned(),
            })
            .expect("add should succeed");
    }

    fn toggle(store: &LoroGroceryStore, id: &str) {
        store
            .apply(GroceryCommand::ToggleChecked { id: id.to_owned() })
            .expect("toggle should succeed");
    }

    fn move_item(store: &LoroGroceryStore, id: &str, to_index: u32) {
        store
            .apply(GroceryCommand::Move {
                id: id.to_owned(),
                to_index,
            })
            .expect("move should succeed");
    }

    fn remove(store: &LoroGroceryStore, id: &str) {
        store
            .apply(GroceryCommand::Remove { id: id.to_owned() })
            .expect("remove should succeed");
    }

    fn snapshot_clone(source: &LoroGroceryStore) -> LoroGroceryStore {
        let snapshot = source.export_snapshot().expect("snapshot should export");
        let replica = LoroGroceryStore::new();
        replica
            .import_snapshot(&snapshot)
            .expect("snapshot should import");
        replica
    }

    fn exchange_full_history(a: &LoroGroceryStore, b: &LoroGroceryStore) {
        let batch_a = a.export_delta(None).expect("a should export");
        let batch_b = b.export_delta(None).expect("b should export");
        a.import_delta(&batch_b.delta).expect("a should import");
        b.import_delta(&batch_a.delta).expect("b should import");
    }

    fn assert_converged(a: &LoroGroceryStore, b: &LoroGroceryStore) -> Vec<GroceryItem> {
        let items_a = a.list_items().expect("a should list");
        let items_b = b.list_items().expect("b should list");
        assert_eq!(items_a, items_b);
        for (index, item) in items_a.iter().enumerate() {
            assert_eq!(item.order, u32::try_from(index).expect("index fits"));
        }
        items_a
    }

    fn find_item<'a>(items: &'a [GroceryItem], id: &str) -> &'a GroceryItem {
        items
            .iter()
            .find(|item| item.id == id)
            .expect("item should be present")
    }

    #[test]
    fn concurrent_adds_from_two_replicas_converge() {
        let a = LoroGroceryStore::new();
        let b = LoroGroceryStore::new();
        add(&a, "milk", "Milk");
        add(&a, "eggs", "Eggs");
        add(&b, "bread", "Bread");

        exchange_full_history(&a, &b);
        let items = assert_converged(&a, &b);
        assert_eq!(items.len(), 3);
        assert_eq!(find_item(&items, "milk").name, "Milk");
        assert_eq!(find_item(&items, "eggs").name, "Eggs");
        assert_eq!(find_item(&items, "bread").name, "Bread");
        assert!(items.iter().all(|item| !item.checked));
    }

    #[test]
    fn concurrent_checkoffs_converge_for_same_and_different_items() {
        let base = LoroGroceryStore::new();
        add(&base, "milk", "Milk");
        add(&base, "bread", "Bread");
        add(&base, "eggs", "Eggs");
        let a = snapshot_clone(&base);
        let b = snapshot_clone(&base);

        toggle(&a, "milk");
        toggle(&a, "bread");
        toggle(&b, "milk");
        toggle(&b, "eggs");
        exchange_full_history(&a, &b);
        let items = assert_converged(&a, &b);
        assert!(find_item(&items, "milk").checked);
        assert!(find_item(&items, "bread").checked);
        assert!(find_item(&items, "eggs").checked);

        toggle(&a, "milk");
        toggle(&b, "milk");
        exchange_full_history(&a, &b);
        let items = assert_converged(&a, &b);
        assert!(!find_item(&items, "milk").checked);
        assert!(find_item(&items, "bread").checked);
        assert!(find_item(&items, "eggs").checked);
    }

    #[test]
    fn concurrent_reorders_converge_deterministically() {
        let base = LoroGroceryStore::new();
        for id in ["a", "b", "c", "d"] {
            add(&base, id, id);
        }
        let a = snapshot_clone(&base);
        let b = snapshot_clone(&base);

        move_item(&a, "a", 3);
        move_item(&a, "d", 1);
        move_item(&b, "c", 0);
        move_item(&b, "d", 3);

        let batch_a = a.export_delta(None).expect("a should export");
        let batch_b = b.export_delta(None).expect("b should export");
        a.import_delta(&batch_b.delta).expect("a should import");
        b.import_delta(&batch_a.delta).expect("b should import");
        let items = assert_converged(&a, &b);
        assert_eq!(items.len(), 4);

        let base_snapshot = base.export_snapshot().expect("base snapshot");
        let c = LoroGroceryStore::new();
        c.import_snapshot(&base_snapshot).expect("c import base");
        c.import_delta(&batch_a.delta).expect("c import a");
        c.import_delta(&batch_b.delta).expect("c import b");

        let d = LoroGroceryStore::new();
        d.import_snapshot(&base_snapshot).expect("d import base");
        d.import_delta(&batch_b.delta).expect("d import b");
        d.import_delta(&batch_a.delta).expect("d import a");

        assert_eq!(c.list_items().expect("c list"), items);
        assert_eq!(d.list_items().expect("d list"), items);
    }

    #[test]
    fn offline_edits_merge_after_reconnect() {
        let base = LoroGroceryStore::new();
        add(&base, "milk", "Milk");
        add(&base, "bread", "Bread");
        add(&base, "eggs", "Eggs");
        add(&base, "butter", "Butter");
        let a = snapshot_clone(&base);
        let b = snapshot_clone(&base);

        add(&a, "apples", "Apples");
        toggle(&a, "milk");
        move_item(&a, "milk", 3);
        remove(&a, "butter");

        add(&b, "bananas", "Bananas");
        toggle(&b, "bread");
        move_item(&b, "bread", 0);

        exchange_full_history(&a, &b);
        let items = assert_converged(&a, &b);
        assert_eq!(items.len(), 5);
        assert!(items.iter().all(|item| item.id != "butter"));
        assert!(find_item(&items, "milk").checked);
        assert!(find_item(&items, "bread").checked);
        assert!(!find_item(&items, "apples").checked);
        assert!(!find_item(&items, "bananas").checked);
    }

    #[test]
    fn delta_export_and_import_advance_version_vector_chain() {
        let a = LoroGroceryStore::new();
        add(&a, "milk", "Milk");
        let first: DeltaBatch = a.export_delta(None).expect("first export");
        assert!(!first.delta.as_bytes().is_empty());

        let b = LoroGroceryStore::new();
        let after_first = b.import_delta(&first.delta).expect("first import");
        assert_eq!(after_first, first.version);
        assert_eq!(b.list_items().expect("b list").len(), 1);

        add(&a, "bread", "Bread");
        let second = a
            .export_delta(Some(&first.version))
            .expect("second export");
        assert_ne!(second.version, first.version);
        assert!(!second.delta.as_bytes().is_empty());
        let after_second = b.import_delta(&second.delta).expect("second import");
        assert_eq!(after_second, second.version);
        let items = b.list_items().expect("b list");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "milk");
        assert_eq!(items[1].id, "bread");

        let exported_again = a
            .export_delta(Some(&first.version))
            .expect("repeat export");
        assert_eq!(exported_again.version, second.version);
        assert!(!exported_again.delta.as_bytes().is_empty());
    }

    #[test]
    fn delta_export_rejects_invalid_version_vector() {
        let store = LoroGroceryStore::new();
        let bad = VersionVector::new(Vec::new());
        let error = store
            .export_delta(Some(&bad))
            .expect_err("empty vv bytes should be invalid");
        assert!(matches!(error, StoreError::Decoding(_)));
    }

    #[test]
    fn snapshot_save_and_load_roundtrip_with_tempfile() {
        let store = LoroGroceryStore::new();
        add(&store, "milk", "  Oat milk  ");
        add(&store, "bread", "Bread");
        add(&store, "eggs", "Eggs");
        toggle(&store, "milk");
        move_item(&store, "eggs", 0);
        let expected = store.list_items().expect("expected list");

        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("nested/state/list.loro");
        store.save_to_path(&path).expect("save");
        assert!(path.exists());

        let loaded = LoroGroceryStore::load_from_path(&path).expect("load");
        assert_eq!(loaded.list_items().expect("loaded list"), expected);

        toggle(&loaded, "bread");
        let original = store.list_items().expect("original list");
        assert!(!find_item(&original, "bread").checked);

        let missing = LoroGroceryStore::load_from_path(directory.path().join("missing.loro"))
            .expect_err("missing file should fail");
        assert!(matches!(missing, StoreError::Backend(_)));

        let corrupt_path = directory.path().join("corrupt.loro");
        std::fs::write(&corrupt_path, b"not a loro snapshot").expect("write corrupt");
        let corrupt = LoroGroceryStore::load_from_path(&corrupt_path)
            .expect_err("corrupt file should fail");
        assert!(matches!(corrupt, StoreError::Decoding(_)));
    }

    #[test]
    fn listeners_fire_after_unlock_and_unsubscribe_works() {
        let store = Arc::new(LoroGroceryStore::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let weak: Weak<LoroGroceryStore> = Arc::downgrade(&store);
        let calls_clone = Arc::clone(&calls);
        let listener: ChangeListener = Arc::new(move || {
            if let Some(store) = weak.upgrade() {
                let _ = store.list_items();
            }
            calls_clone.fetch_add(1, Ordering::SeqCst);
        });
        let subscription = store.subscribe(listener).expect("subscribe");

        add(&store, "milk", "Milk");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        toggle(&store, "milk");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        move_item(&store, "milk", 0);
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        remove(&store, "milk");
        assert_eq!(calls.load(Ordering::SeqCst), 4);

        store.unsubscribe(subscription).expect("unsubscribe");
        assert_eq!(
            store.unsubscribe(subscription),
            Err(StoreError::UnknownSubscription(subscription))
        );
        assert_eq!(
            store.unsubscribe(999),
            Err(StoreError::UnknownSubscription(999))
        );
        add(&store, "bread", "Bread");
        assert_eq!(calls.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn imports_notify_only_when_state_changes() {
        let a = LoroGroceryStore::new();
        let b = LoroGroceryStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);
        b.subscribe(Arc::new(move || {
            calls_clone.fetch_add(1, Ordering::SeqCst);
        }))
        .expect("subscribe");

        add(&a, "milk", "Milk");
        let batch = a.export_delta(None).expect("export");
        b.import_delta(&batch.delta).expect("first import");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        b.import_delta(&batch.delta).expect("duplicate import");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let snapshot = b.export_snapshot().expect("snapshot");
        b.import_snapshot(&snapshot).expect("same snapshot");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        add(&a, "bread", "Bread");
        let next = a.export_delta(None).expect("next export");
        b.import_delta(&next.delta).expect("merge new state");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        b.import_delta(&batch.delta).expect("old import no-op");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn validation_errors_are_reported_without_mutation() {
        let store = LoroGroceryStore::new();

        assert_eq!(
            store.apply(GroceryCommand::Add {
                id: "   ".to_owned(),
                name: "Milk".to_owned(),
            }),
            Err(StoreError::Domain(DomainError::EmptyId))
        );
        assert_eq!(
            store.apply(GroceryCommand::Add {
                id: "milk".to_owned(),
                name: " \t ".to_owned(),
            }),
            Err(StoreError::Domain(DomainError::EmptyName))
        );
        assert!(store.list_items().expect("list").is_empty());

        add(&store, "milk", "  Oat milk  ");
        let items = store.list_items().expect("list");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Oat milk");
        assert!(!items[0].checked);
        assert_eq!(items[0].order, 0);

        assert_eq!(
            store.apply(GroceryCommand::Add {
                id: "milk".to_owned(),
                name: "Other".to_owned(),
            }),
            Err(StoreError::Domain(DomainError::DuplicateItem(
                "milk".to_owned()
            )))
        );
        assert_eq!(
            store.apply(GroceryCommand::ToggleChecked {
                id: "missing".to_owned(),
            }),
            Err(StoreError::Domain(DomainError::ItemNotFound(
                "missing".to_owned()
            )))
        );
        assert_eq!(
            store.apply(GroceryCommand::Move {
                id: "missing".to_owned(),
                to_index: 0,
            }),
            Err(StoreError::Domain(DomainError::ItemNotFound(
                "missing".to_owned()
            )))
        );
        assert_eq!(
            store.apply(GroceryCommand::Move {
                id: "milk".to_owned(),
                to_index: 1,
            }),
            Err(StoreError::Domain(DomainError::MoveOutOfBounds {
                index: 1,
                len: 1,
            }))
        );
        assert_eq!(
            store.apply(GroceryCommand::Remove {
                id: "missing".to_owned(),
            }),
            Err(StoreError::Domain(DomainError::ItemNotFound(
                "missing".to_owned()
            )))
        );

        add(&store, "bread", "Bread");
        assert_eq!(
            store.apply(GroceryCommand::Move {
                id: "milk".to_owned(),
                to_index: 2,
            }),
            Err(StoreError::Domain(DomainError::MoveOutOfBounds {
                index: 2,
                len: 2,
            }))
        );
        move_item(&store, "milk", 1);
        let items = store.list_items().expect("list");
        assert_eq!(
            items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec!["bread", "milk"]
        );
        assert_eq!(items[0].order, 0);
        assert_eq!(items[1].order, 1);

        remove(&store, "milk");
        let items = store.list_items().expect("list");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "bread");
        assert_eq!(items[0].order, 0);
        assert_eq!(
            store.apply(GroceryCommand::Remove {
                id: "milk".to_owned(),
            }),
            Err(StoreError::Domain(DomainError::ItemNotFound(
                "milk".to_owned()
            )))
        );
    }

    #[test]
    fn malformed_snapshot_and_delta_are_decoding_errors() {
        let store = LoroGroceryStore::new();
        let bad_snapshot = CrdtSnapshot::new(b"not a loro snapshot".to_vec());
        assert!(matches!(
            store.import_snapshot(&bad_snapshot),
            Err(StoreError::Decoding(_))
        ));
        let bad_delta = CrdtDelta::new(b"not a loro delta".to_vec());
        assert!(matches!(
            store.import_delta(&bad_delta),
            Err(StoreError::Decoding(_))
        ));
        assert!(store.list_items().expect("list").is_empty());
    }

    #[test]
    fn list_items_skips_dangling_ids() {
        let store = LoroGroceryStore::new();
        add(&store, "milk", "Milk");
        {
            let guard = store.lock().expect("lock");
            let list = guard.doc.get_movable_list(ORDER_KEY);
            list.push("dangling").expect("push dangling id");
            guard.doc.commit();
        }
        let items = store.list_items().expect("list");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "milk");
        assert_eq!(items[0].order, 0);
    }
}
