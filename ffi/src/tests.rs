use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::mock::{LoopbackNetwork, MemoryStore, MockTransportFactory};

struct RecordingListener {
    latest: Mutex<Option<Vec<GroceryItemRecord>>>,
    history: Mutex<Vec<Vec<GroceryItemRecord>>>,
    calls: AtomicUsize,
}

impl RecordingListener {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            latest: Mutex::new(None),
            history: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        })
    }

    fn latest(&self) -> Option<Vec<GroceryItemRecord>> {
        lock(&self.latest).clone()
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl StoreListener for RecordingListener {
    fn on_items_changed(&self, items: Vec<GroceryItemRecord>) {
        *lock(&self.latest) = Some(items.clone());
        lock(&self.history).push(items);
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
}

fn fresh_apps() -> (Arc<GroceryApp>, Arc<GroceryApp>) {
    let network = LoopbackNetwork::new();
    let factory: Arc<dyn SyncSessionFactory> =
        Arc::new(MockTransportFactory::new(Arc::clone(&network)));
    let a = GroceryApp::with_parts(Arc::new(MemoryStore::new()), Arc::clone(&factory));
    let b = GroceryApp::with_parts(Arc::new(MemoryStore::new()), factory);
    (a, b)
}

fn mock_factory(network: &Arc<LoopbackNetwork>) -> Arc<dyn SyncSessionFactory> {
    Arc::new(MockTransportFactory::new(Arc::clone(network)))
}

fn mock_app(network: &Arc<LoopbackNetwork>) -> Arc<GroceryApp> {
    GroceryApp::with_parts(Arc::new(MemoryStore::new()), mock_factory(network))
}

fn invite_for(ticket: &str) -> (SharedListProfile, String) {
    let profile = SharedListProfile {
        list_id: "list-1".to_owned(),
        secret: "secret-1".to_owned(),
        anchor_ticket: ticket.to_owned(),
    };
    let code = create_invite_code(profile.clone()).expect("invite code");
    (profile, code)
}

fn wait_for<F>(label: &str, condition: F)
where
    F: Fn() -> bool,
{
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if condition() {
            return;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for {label}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn names(items: &[GroceryItemRecord]) -> Vec<&str> {
    items.iter().map(|item| item.name.as_str()).collect()
}

fn id_of(app: &GroceryApp, name: &str) -> String {
    app.list_items()
        .expect("list succeeds")
        .into_iter()
        .find(|item| item.name == name)
        .unwrap_or_else(|| panic!("missing item {name}"))
        .id
}

#[test]
fn add_toggle_move_remove_and_ordering() {
    let app = GroceryApp::with_parts(
        Arc::new(MemoryStore::new()),
        Arc::new(MockTransportFactory::new(LoopbackNetwork::new())),
    );

    app.add_item("  Milk  ".to_owned()).expect("add milk");
    app.add_item("Eggs".to_owned()).expect("add eggs");
    app.add_item("Bread".to_owned()).expect("add bread");

    let items = app.list_items().expect("list");
    assert_eq!(names(&items), vec!["Milk", "Eggs", "Bread"]);
    assert_eq!(items.iter().map(|item| item.order).collect::<Vec<_>>(), vec![0, 1, 2]);
    assert!(items.iter().all(|item| !item.checked));
    let milk_id = id_of(&app, "Milk");
    let bread_id = id_of(&app, "Bread");

    app.toggle_checked(milk_id.clone()).expect("toggle milk");
    let items = app.list_items().expect("list after toggle");
    assert!(items[0].checked);
    assert!(!items[1].checked);

    app.move_item(bread_id.clone(), 0).expect("move bread");
    let items = app.list_items().expect("list after move");
    assert_eq!(names(&items), vec!["Bread", "Milk", "Eggs"]);
    assert_eq!(items.iter().map(|item| item.order).collect::<Vec<_>>(), vec![0, 1, 2]);

    app.remove_item(milk_id).expect("remove milk");
    let items = app.list_items().expect("list after remove");
    assert_eq!(names(&items), vec!["Bread", "Eggs"]);
    assert_eq!(items.iter().map(|item| item.order).collect::<Vec<_>>(), vec![0, 1]);
}

#[test]
fn errors_map_to_readable_messages() {
    let app = GroceryApp::with_parts(
        Arc::new(MemoryStore::new()),
        Arc::new(MockTransportFactory::new(LoopbackNetwork::new())),
    );

    let error = app.add_item("   ".to_owned()).expect_err("empty name rejected");
    assert_eq!(
        error,
        GroceryError::Domain {
            reason: "item name must not be empty".to_owned()
        }
    );
    assert_eq!(error.to_string(), "item name must not be empty");

    let error = app
        .toggle_checked("missing".to_owned())
        .expect_err("missing item rejected");
    assert_eq!(
        error,
        GroceryError::Domain {
            reason: "item not found: missing".to_owned()
        }
    );

    app.add_item("Milk".to_owned()).expect("add milk");
    let error = app
        .move_item(id_of(&app, "Milk"), 3)
        .expect_err("out of bounds rejected");
    assert_eq!(
        error,
        GroceryError::Domain {
            reason: "cannot move item to index 3 in a list of 1 items".to_owned()
        }
    );

    let error = app
        .join_session("   ".to_owned())
        .expect_err("blank ticket rejected");
    assert!(matches!(error, GroceryError::InvalidTicket { .. }));
    assert!(error.to_string().contains("ticket must not be empty"));

    let error = app
        .join_session("bogus-ticket".to_owned())
        .expect_err("unknown ticket rejected");
    assert!(matches!(error, GroceryError::Transport { .. }));
    assert!(error.to_string().contains("could not join session"));

    let store_error = GroceryError::from_store(StoreError::Backend("disk offline".to_owned()));
    assert_eq!(
        store_error,
        GroceryError::Store {
            reason: "store backend error: disk offline".to_owned()
        }
    );
}

#[test]
fn listener_receives_initial_state_and_local_updates() {
    let app = GroceryApp::with_parts(
        Arc::new(MemoryStore::new()),
        Arc::new(MockTransportFactory::new(LoopbackNetwork::new())),
    );
    app.add_item("Milk".to_owned()).expect("add milk");
    app.add_item("Eggs".to_owned()).expect("add eggs");

    let listener = RecordingListener::new();
    app.set_listener(listener.clone()).expect("set listener");

    assert_eq!(listener.calls(), 1);
    assert_eq!(
        names(&listener.latest().expect("initial emission")),
        vec!["Milk", "Eggs"]
    );

    app.add_item("Bread".to_owned()).expect("add bread");
    assert!(listener.calls() >= 2);
    let latest = listener.latest().expect("updated emission");
    assert_eq!(names(&latest), vec!["Milk", "Eggs", "Bread"]);

    let calls_before_clear = listener.calls();
    app.clear_listener();
    app.add_item("Butter".to_owned()).expect("add butter");
    assert_eq!(listener.calls(), calls_before_clear);

    let replacement = RecordingListener::new();
    app.set_listener(replacement.clone()).expect("replace listener");
    assert_eq!(replacement.calls(), 1);
    assert_eq!(
        names(&replacement.latest().expect("replacement initial")),
        vec!["Milk", "Eggs", "Bread", "Butter"]
    );
    app.toggle_checked(id_of(&app, "Butter"))
        .expect("toggle butter");
    assert_eq!(
        replacement
            .latest()
            .expect("replacement update")
            .iter()
            .find(|item| item.name == "Butter")
            .map(|item| item.checked),
        Some(true)
    );
}

#[test]
fn live_two_app_sync_propagates_both_directions() {
    let (a, b) = fresh_apps();
    let a_listener = RecordingListener::new();
    let b_listener = RecordingListener::new();
    a.set_listener(a_listener.clone()).expect("a listener");
    b.set_listener(b_listener.clone()).expect("b listener");

    let ticket = a.start_host().expect("host");
    assert!(!ticket.is_empty());
    assert!(a.is_syncing());
    b.join_session(ticket).expect("join");
    assert!(b.is_syncing());

    a.add_item("Milk".to_owned()).expect("add milk");
    wait_for("milk on b", || {
        b.list_items()
            .is_ok_and(|items| items.len() == 1 && items[0].name == "Milk")
    });
    let b_items = b.list_items().expect("b list");
    assert_eq!(names(&b_items), vec!["Milk"]);
    assert!(!b_items[0].checked);
    let milk_id = b_items[0].id.clone();
    wait_for("b listener milk", || {
        b_listener
            .latest()
            .is_some_and(|items| items.iter().any(|item| item.name == "Milk"))
    });

    a.add_item("Eggs".to_owned()).expect("add eggs");
    wait_for("eggs on b", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Eggs"])
    });

    a.toggle_checked(milk_id.clone()).expect("toggle milk");
    wait_for("toggled milk on b", || {
        b.list_items().is_ok_and(|items| {
            items
                .iter()
                .any(|item| item.id == milk_id && item.checked)
        })
    });
    wait_for("b listener sees toggled milk", || {
        b_listener.latest().is_some_and(|items| {
            items
                .iter()
                .any(|item| item.id == milk_id && item.checked)
        })
    });

    let eggs_id_on_a = id_of(&a, "Eggs");
    a.move_item(eggs_id_on_a, 0).expect("move eggs on a");
    wait_for("reordered on b", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Eggs", "Milk"])
    });

    a.remove_item(milk_id.clone()).expect("remove milk on a");
    wait_for("milk removed on b", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Eggs"])
    });

    b.add_item("Bread".to_owned()).expect("add bread on b");
    wait_for("bread on a", || {
        a.list_items().is_ok_and(|items| {
            names(&items) == vec!["Eggs", "Bread"]
        })
    });
    let bread_id = id_of(&b, "Bread");
    b.toggle_checked(bread_id.clone()).expect("toggle bread");
    wait_for("toggled bread on a", || {
        a.list_items().is_ok_and(|items| {
            items
                .iter()
                .any(|item| item.id == bread_id && item.checked)
        })
    });
    b.move_item(bread_id.clone(), 0).expect("move bread on b");
    wait_for("reordered bread on a", || {
        a.list_items()
            .is_ok_and(|items| names(&items) == vec!["Bread", "Eggs"])
    });
    let eggs_id_on_b = id_of(&b, "Eggs");
    b.remove_item(eggs_id_on_b).expect("remove eggs on b");
    wait_for("eggs removed on a", || {
        a.list_items()
            .is_ok_and(|items| names(&items) == vec!["Bread"])
    });
    wait_for("a listener sees final state", || {
        a_listener
            .latest()
            .is_some_and(|items| names(&items) == vec!["Bread"])
    });
    wait_for("b listener sees final state", || {
        b_listener
            .latest()
            .is_some_and(|items| names(&items) == vec!["Bread"])
    });

    a.stop_sync().expect("stop a");
    b.stop_sync().expect("stop b");
    assert!(!a.is_syncing());
    assert!(!b.is_syncing());
}

#[test]
fn start_host_replaces_previous_session_and_drop_is_safe() {
    let (a, b) = fresh_apps();
    let first = a.start_host().expect("first host");
    drop(b);
    let second = a.start_host().expect("second host");
    assert_ne!(first, second);
    assert!(a.is_syncing());
    a.stop_sync().expect("stop");
    assert!(!a.is_syncing());
}

#[test]
fn real_adapters_sync_live() {
    let a = GroceryApp::with_parts(
        adapters::new_grocery_store(),
        adapters::new_loopback_transport_factory(),
    );
    let b = GroceryApp::with_parts(
        adapters::new_grocery_store(),
        adapters::new_loopback_transport_factory(),
    );
    let a_listener = RecordingListener::new();
    let b_listener = RecordingListener::new();
    a.set_listener(a_listener.clone()).expect("listener a");
    b.set_listener(b_listener.clone()).expect("listener b");

    let ticket = a.start_host().expect("host with real transport");
    assert!(ticket.starts_with("groceries-ticket-v1:"));
    b.join_session(ticket).expect("join real host");

    a.add_item("Milk".to_owned()).expect("add milk on a");
    wait_for("milk on b over real transport", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk"])
    });

    b.add_item("Bread".to_owned()).expect("add bread on b");
    wait_for("bread on a over real transport", || {
        a.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread"])
    });

    let milk_id = id_of(&a, "Milk");
    b.toggle_checked(milk_id.clone()).expect("toggle milk");
    wait_for("milk checked on a over real transport", || {
        a.list_items().is_ok_and(|items| {
            items
                .iter()
                .any(|item| item.id == milk_id && item.checked)
        })
    });

    let bread_id = id_of(&b, "Bread");
    a.move_item(bread_id.clone(), 0).expect("move bread");
    wait_for("bread reordered on b over real transport", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Bread", "Milk"])
    });

    wait_for("b listener sees synced state", || {
        b_listener
            .latest()
            .is_some_and(|items| names(&items) == vec!["Bread", "Milk"])
    });

    a.stop_sync().expect("stop a");
    b.stop_sync().expect("stop b");
}

#[test]
fn invite_code_roundtrip_and_malformed_rejected() {
    let profile = SharedListProfile {
        list_id: "list-1".to_owned(),
        secret: "secret-1".to_owned(),
        anchor_ticket: "groceries-ticket-v1:abc".to_owned(),
    };
    let code = create_invite_code(profile.clone()).expect("encode invite");
    assert!(code.starts_with("groceries-invite-v1:"));
    assert_eq!(parse_invite_code(code).expect("parse invite"), profile);

    for bad in [
        "",
        "   \n ",
        "not-an-invite",
        "groceries-invite-v2:{}",
        "groceries-invite-v1:",
        "groceries-invite-v1:{",
        "groceries-invite-v1:{\"list_id\":\"only\"}",
    ] {
        let error = parse_invite_code(bad.to_owned()).expect_err("malformed invite rejected");
        assert!(
            matches!(error, GroceryError::InvalidInvite { .. }),
            "unexpected error for {bad:?}: {error:?}"
        );
    }
}

#[test]
fn snapshot_roundtrip_and_open_local_restores_items() {
    let app = open_local_grocery_app(None).expect("open local");
    assert!(!app.is_syncing());
    assert!(app.invite_code().is_none());
    assert!(app.shared_list_profile().is_none());

    app.add_item("Milk".to_owned()).expect("add milk");
    app.add_item("Eggs".to_owned()).expect("add eggs");
    let snapshot = app.snapshot_bytes().expect("export snapshot");
    assert!(!snapshot.is_empty());

    let restored = open_local_grocery_app(Some(snapshot)).expect("reopen local");
    assert!(!restored.is_syncing());
    let items = restored.list_items().expect("restored list");
    assert_eq!(names(&items), vec!["Milk", "Eggs"]);

    let error = match open_local_grocery_app(Some(vec![1, 2, 3])) {
        Err(error) => error,
        Ok(_) => panic!("garbage snapshot should be rejected"),
    };
    assert!(matches!(error, GroceryError::Store { .. }));
}

#[test]
fn open_shared_list_and_connect_shared_list_auto_connect_to_hub_anchor() {
    let network = LoopbackNetwork::new();
    let anchor = mock_app(&network);
    anchor.add_item("Milk".to_owned()).expect("anchor milk");
    let ticket = anchor.start_host().expect("anchor host");
    let (profile, invite) = invite_for(&ticket);

    let client = open_shared_list_with_parts(
        invite.clone(),
        None,
        Arc::new(MemoryStore::new()),
        mock_factory(&network),
    )
    .expect("open shared list");
    assert!(client.is_syncing());
    assert_eq!(client.shared_list_profile(), Some(profile.clone()));
    assert_eq!(client.invite_code(), Some(invite.clone()));
    wait_for("initial milk on shared client", || {
        client
            .list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk"])
    });
    client.add_item("Bread".to_owned()).expect("client bread");
    wait_for("bread on anchor", || {
        anchor
            .list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread"])
    });

    let joined = open_local_with_parts(
        None,
        Arc::new(MemoryStore::new()),
        mock_factory(&network),
    )
    .expect("open local");
    assert!(joined.invite_code().is_none());
    joined
        .connect_shared_list(invite.clone())
        .expect("connect shared");
    assert!(joined.is_syncing());
    assert_eq!(joined.shared_list_profile(), Some(profile.clone()));
    wait_for("items on connected client", || {
        joined
            .list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread"])
    });

    let error = joined
        .connect_shared_list("bogus-invite".to_owned())
        .expect_err("bad invite rejected");
    assert!(matches!(error, GroceryError::InvalidInvite { .. }));
    assert!(joined.is_syncing());

    joined.stop_sync().expect("stop joined");
    assert!(!joined.is_syncing());
    assert_eq!(joined.shared_list_profile(), Some(profile));
    client.stop_sync().expect("stop client");
    anchor.stop_sync().expect("stop anchor");
    assert!(!client.is_syncing());
    assert!(!anchor.is_syncing());
}

#[test]
fn open_shared_list_exported_remembers_profile() {
    let profile = SharedListProfile {
        list_id: "list-exported".to_owned(),
        secret: "secret-exported".to_owned(),
        // Correct prefix but invalid JSON keeps the real transport from binding.
        anchor_ticket: "groceries-ticket-v1:notjson".to_owned(),
    };
    let invite = create_invite_code(profile.clone()).expect("inventory invite");
    let app = open_shared_list_grocery_app(invite.clone(), None).expect("open shared exported");
    assert_eq!(app.shared_list_profile(), Some(profile));
    assert_eq!(app.invite_code(), Some(invite));
    assert!(app.is_syncing());
    app.stop_sync().expect("stop exported shared app");
    assert!(!app.is_syncing());

    let error = match open_shared_list_grocery_app("bad".to_owned(), None) {
        Err(error) => error,
        Ok(_) => panic!("invalid invite should be rejected"),
    };
    assert!(matches!(error, GroceryError::InvalidInvite { .. }));
}

#[test]
fn hub_host_syncs_multiple_clients_concurrently_and_peer_close_keeps_hub() {
    let network = LoopbackNetwork::new();
    let anchor = mock_app(&network);
    let ticket = anchor.start_host().expect("host hub");
    let (_profile, invite) = invite_for(&ticket);
    let b = open_shared_list_with_parts(
        invite.clone(),
        None,
        Arc::new(MemoryStore::new()),
        mock_factory(&network),
    )
    .expect("open b");
    let c = open_shared_list_with_parts(
        invite,
        None,
        Arc::new(MemoryStore::new()),
        mock_factory(&network),
    )
    .expect("open c");
    assert!(anchor.is_syncing());
    assert!(b.is_syncing());
    assert!(c.is_syncing());

    anchor.add_item("Milk".to_owned()).expect("anchor milk");
    wait_for("milk on b", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk"])
    });
    wait_for("milk on c", || {
        c.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk"])
    });

    b.add_item("Bread".to_owned()).expect("b bread");
    wait_for("bread on anchor", || {
        anchor
            .list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread"])
    });
    wait_for("bread on c", || {
        c.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread"])
    });

    c.add_item("Eggs".to_owned()).expect("c eggs");
    wait_for("eggs on anchor", || {
        anchor
            .list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread", "Eggs"])
    });
    wait_for("eggs on b", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread", "Eggs"])
    });

    b.stop_sync().expect("stop b");
    assert!(!b.is_syncing());
    assert!(anchor.is_syncing());
    assert!(c.is_syncing());

    anchor.add_item("Jam".to_owned()).expect("anchor jam");
    wait_for("jam on c after b closed", || {
        c.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread", "Eggs", "Jam"])
    });
    c.add_item("Butter".to_owned()).expect("c butter");
    wait_for("butter on anchor after b closed", || {
        anchor.list_items().is_ok_and(|items| {
            names(&items) == vec!["Milk", "Bread", "Eggs", "Jam", "Butter"]
        })
    });

    anchor.stop_sync().expect("stop anchor");
    assert!(!anchor.is_syncing());
    c.stop_sync().expect("stop c");
    assert!(!c.is_syncing());
}

#[test]
fn active_modes_replace_each_other_and_auto_reconnect_survives_disconnect() {
    let network = LoopbackNetwork::new();
    let anchor = mock_app(&network);
    anchor.add_item("Milk".to_owned()).expect("anchor milk");
    let anchor_ticket = anchor.start_host().expect("anchor host");
    let (_profile, invite) = invite_for(&anchor_ticket);

    let app = mock_app(&network);
    app.connect_shared_list(invite.clone()).expect("connect");
    assert!(app.is_syncing());
    wait_for("initial shared sync", || {
        app.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk"])
    });

    // Starting a host cancels the auto-connect loop and takes over syncing.
    let own_ticket = app.start_host().expect("take over hosting");
    assert_ne!(own_ticket, anchor_ticket);
    assert!(app.is_syncing());

    let b = mock_app(&network);
    b.join_session(own_ticket).expect("join own hub");
    assert!(b.is_syncing());
    b.connect_shared_list(invite).expect("replace join with shared");
    assert!(b.is_syncing());
    wait_for("reconnected shared client", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk"])
    });

    // Stopping the anchor leaves the auto-reconnect loop active until stopped.
    anchor.stop_sync().expect("stop anchor");
    assert!(!anchor.is_syncing());
    assert!(b.is_syncing());

    b.stop_sync().expect("stop b");
    app.stop_sync().expect("stop app");
    assert!(!b.is_syncing());
    assert!(!app.is_syncing());
}

#[test]
fn start_host_falls_back_to_single_peer_when_hub_unsupported() {
    let network = LoopbackNetwork::new();
    let factory: Arc<dyn SyncSessionFactory> =
        Arc::new(MockTransportFactory::new_single_peer(Arc::clone(&network)));
    let a = GroceryApp::with_parts(Arc::new(MemoryStore::new()), Arc::clone(&factory));
    let b = GroceryApp::with_parts(Arc::new(MemoryStore::new()), factory);
    let ticket = a.start_host().expect("fallback host");
    assert!(a.is_syncing());
    b.join_session(ticket).expect("join fallback host");
    assert!(b.is_syncing());

    a.add_item("Milk".to_owned()).expect("add milk");
    wait_for("milk on fallback peer", || {
        b.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk"])
    });
    b.add_item("Bread".to_owned()).expect("add bread");
    wait_for("bread on fallback host", || {
        a.list_items()
            .is_ok_and(|items| names(&items) == vec!["Milk", "Bread"])
    });

    a.stop_sync().expect("stop a");
    b.stop_sync().expect("stop b");
    assert!(!a.is_syncing());
    assert!(!b.is_syncing());
}
