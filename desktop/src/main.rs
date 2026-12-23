//! GPUI desktop client for the local-first, peer-to-peer groceries list.
//!
//! The window owns a real [`demo_ffi::GroceryApp`] controller (Loro CRDT store
//! plus iroh transport). Local mutations and remote peer deltas arrive through
//! the [`StoreListener`](demo_ffi::StoreListener) bridge in [`bridge`], which
//! the foreground task polls to call `cx.notify()`.

mod bridge;
mod persistence;
mod theme;

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use demo_ffi::{GroceryApp as FfiGroceryApp, GroceryError, GroceryItemRecord};
use gpui::{
    Animation, AnimationExt, App, Bounds, ClickEvent, Context, Div, ElementId, Entity, Focusable,
    FontWeight, KeyBinding, QuitMode, Render, Stateful, Subscription, Task, Window, WindowBounds,
    WindowOptions, actions, div, prelude::*, px, rgb, rgb_to_hsla, size,
};
use gpui_ce_elements::editable_text::{
    EditableTextState, StringStorage, TextChanged,
    actions::{DEFAULT_INPUT_CONTEXT, default_bindings},
    text_input,
};

use crate::bridge::{ItemsListener, ItemsState};
use crate::persistence::Persistence;
use crate::theme::{Theme, ThemeMode};

const APP_CONTEXT: &str = "Groceries";

actions!(groceries, [SubmitInput]);

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SyncStatus {
    Idle,
    StartingHost,
    Hosting { ticket: String },
    Joining,
    Joined,
    ConnectingShared,
    SharedList,
}

impl SyncStatus {
    fn label(&self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::StartingHost => "Starting host…",
            Self::Hosting { .. } => "Hosting",
            Self::Joining => "Joining session…",
            Self::Joined => "Joined",
            Self::ConnectingShared => "Connecting shared list…",
            Self::SharedList => "Shared list",
        }
    }

    fn ticket(&self) -> Option<&str> {
        match self {
            Self::Hosting { ticket } => Some(ticket),
            _ => None,
        }
    }

    fn is_connected(&self) -> bool {
        matches!(self, Self::Hosting { .. } | Self::Joined | Self::SharedList)
    }
}

struct GroceryApp {
    controller: Arc<FfiGroceryApp>,
    listener_state: Arc<ItemsState>,
    _listener: Arc<ItemsListener>,
    seen_revision: u64,
    items: Vec<GroceryItemRecord>,
    item_input: Entity<EditableTextState>,
    ticket_input: Entity<EditableTextState>,
    invite_input: Entity<EditableTextState>,
    persistence: Option<Persistence>,
    shared_list_invite: Option<String>,
    theme_mode: ThemeMode,
    _appearance_subscription: Subscription,
    sync_status: SyncStatus,
    syncing: bool,
    network_busy: bool,
    ticket_copied: bool,
    action_error: Option<String>,
    sync_error: Option<String>,
    storage_error: Option<String>,
    _subscriptions: Vec<Subscription>,
    _poll_task: Task<()>,
    _network_task: Option<Task<()>>,
}

impl GroceryApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut startup_errors = Vec::new();
        let persistence = match Persistence::from_env() {
            Ok(persistence) => Some(persistence),
            Err(error) => {
                startup_errors.push(error);
                None
            }
        };

        let snapshot = match &persistence {
            Some(persistence) => match persistence.read_snapshot() {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    startup_errors.push(error);
                    None
                }
            },
            None => None,
        };
        let saved_invite = match &persistence {
            Some(persistence) => match persistence.read_invite() {
                Ok(invite) => invite,
                Err(error) => {
                    startup_errors.push(error);
                    None
                }
            },
            None => None,
        };

        let (controller, opened_shared) =
            open_controller(saved_invite.as_deref(), snapshot, &mut startup_errors);
        let shared_list_invite = controller
            .invite_code()
            .and_then(|code| {
                let trimmed = code.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            })
            .or_else(|| opened_shared.then_some(saved_invite).flatten());
        let initial_sync_status = if shared_list_invite.is_some() {
            SyncStatus::SharedList
        } else {
            SyncStatus::Idle
        };

        let mut initial_error = (!startup_errors.is_empty()).then(|| startup_errors.join(" · "));
        let initial_items = match controller.list_items() {
            Ok(items) => items,
            Err(error) => {
                initial_error = Some(error.to_string());
                Vec::new()
            }
        };

        let listener_state = Arc::new(ItemsState::new(initial_items));
        let listener = Arc::new(ItemsListener::new(Arc::clone(&listener_state)));
        let listener_dyn: Arc<dyn demo_ffi::StoreListener> = listener.clone();
        let mut listener_error = None;
        if let Err(error) = controller.set_listener(listener_dyn) {
            listener_error = Some(error.to_string());
        }

        let items = listener_state.snapshot();
        let seen_revision = listener_state.revision();
        let action_error = initial_error.or(listener_error);

        let item_input = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let ticket_input = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let invite_input = cx.new(|cx| EditableTextState::new(StringStorage::default(), cx));
        let subscriptions = vec![
            cx.subscribe(&item_input, |_, _, _: &TextChanged, cx| cx.notify()),
            cx.subscribe(&ticket_input, |_, _, _: &TextChanged, cx| cx.notify()),
            cx.subscribe(&invite_input, |_, _, _: &TextChanged, cx| cx.notify()),
        ];

        let weak = cx.weak_entity();
        let appearance_subscription = window.observe_window_appearance(move |_window, cx| {
            let _ = weak.update(cx, |_app, cx| cx.notify());
        });

        let poll_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let updated = this.update(cx, |app, cx| {
                    let items_changed = app.pull_listener();
                    let sync_changed = app.reconcile_sync_state();
                    if items_changed || sync_changed {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        });

        window.focus(&item_input.focus_handle(cx), cx);

        Self {
            controller,
            listener_state,
            _listener: listener,
            seen_revision,
            items,
            item_input,
            ticket_input,
            invite_input,
            persistence,
            shared_list_invite,
            theme_mode: ThemeMode::System,
            _appearance_subscription: appearance_subscription,
            sync_status: initial_sync_status,
            syncing: false,
            network_busy: false,
            ticket_copied: false,
            action_error,
            sync_error: None,
            storage_error: None,
            _subscriptions: subscriptions,
            _poll_task: poll_task,
            _network_task: None,
        }
    }

    fn pull_listener(&mut self) -> bool {
        let revision = self.listener_state.revision();
        if revision == self.seen_revision {
            return false;
        }
        let items = self.listener_state.snapshot();
        self.seen_revision = revision;
        self.persist_snapshot();
        if items == self.items {
            return false;
        }
        self.items = items;
        true
    }

    fn persist_snapshot(&mut self) {
        let Some(persistence) = self.persistence.clone() else {
            return;
        };
        let bytes = match self.controller.snapshot_bytes() {
            Ok(bytes) => bytes,
            Err(error) => {
                self.storage_error = Some(format!("Could not export list snapshot: {error}"));
                return;
            }
        };
        match persistence.write_snapshot(&bytes) {
            Ok(()) => self.storage_error = None,
            Err(error) => self.storage_error = Some(error),
        }
    }

    fn reconcile_sync_state(&mut self) -> bool {
        let mut changed = false;
        let syncing = self.controller.is_syncing();
        if self.syncing != syncing {
            self.syncing = syncing;
            changed = true;
        }
        if !self.network_busy && !syncing && self.sync_status.is_connected() {
            self.sync_status = SyncStatus::Idle;
            changed = true;
        }
        changed
    }

    fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme_mode = self.theme_mode.cycle();
        cx.notify();
    }

    fn submit_input(&mut self, _: &SubmitInput, window: &mut Window, cx: &mut Context<Self>) {
        let invite_focused = self.invite_input.focus_handle(cx).is_focused(window);
        let ticket_focused = self.ticket_input.focus_handle(cx).is_focused(window);
        if invite_focused {
            self.connect_shared_list(cx);
        } else if ticket_focused {
            self.join_from_input(cx);
        } else {
            self.add_from_input(cx);
        }
    }

    fn add_from_input(&mut self, cx: &mut Context<Self>) {
        let name = self.item_input.read(cx).as_str().to_string();
        match self.controller.add_item(name) {
            Ok(()) => {
                self.action_error = None;
                self.item_input
                    .update(cx, |input, cx| input.emplace("", cx));
                self.pull_listener();
            }
            Err(error) => {
                self.action_error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn handle_mutation(&mut self, result: Result<(), GroceryError>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => {
                self.action_error = None;
                self.pull_listener();
            }
            Err(error) => {
                self.action_error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn toggle_item(&mut self, id: &str, cx: &mut Context<Self>) {
        let result = self.controller.toggle_checked(id.to_owned());
        self.handle_mutation(result, cx);
    }

    fn move_item_by(&mut self, id: &str, delta: isize, cx: &mut Context<Self>) {
        let Some(index) = self.items.iter().position(|item| item.id == id) else {
            return;
        };
        let Some(target) = index.checked_add_signed(delta) else {
            return;
        };
        if target >= self.items.len() {
            return;
        }
        let Ok(to_index) = u32::try_from(target) else {
            return;
        };
        let result = self.controller.move_item(id.to_owned(), to_index);
        self.handle_mutation(result, cx);
    }

    fn remove_item(&mut self, id: &str, cx: &mut Context<Self>) {
        let result = self.controller.remove_item(id.to_owned());
        self.handle_mutation(result, cx);
    }

    fn host(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.network_busy {
            return;
        }
        self.network_busy = true;
        self.sync_error = None;
        self.ticket_copied = false;
        self.sync_status = SyncStatus::StartingHost;
        let controller = Arc::clone(&self.controller);
        self._network_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    controller.start_host().map_err(|error| error.to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.network_busy = false;
                match result {
                    Ok(ticket) => {
                        app.sync_status = SyncStatus::Hosting { ticket };
                        app.sync_error = None;
                    }
                    Err(message) => {
                        app.sync_status = SyncStatus::Idle;
                        app.sync_error = Some(message);
                    }
                }
                app.reconcile_sync_state();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn join_from_input(&mut self, cx: &mut Context<Self>) {
        if self.network_busy {
            return;
        }
        let ticket = self.ticket_input.read(cx).as_str().to_string();
        self.network_busy = true;
        self.sync_error = None;
        self.ticket_copied = false;
        self.sync_status = SyncStatus::Joining;
        let controller = Arc::clone(&self.controller);
        self._network_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    controller
                        .join_session(ticket)
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.network_busy = false;
                match result {
                    Ok(()) => {
                        app.sync_status = SyncStatus::Joined;
                        app.sync_error = None;
                    }
                    Err(message) => {
                        app.sync_status = SyncStatus::Idle;
                        app.sync_error = Some(message);
                    }
                }
                app.reconcile_sync_state();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn connect_shared_list(&mut self, cx: &mut Context<Self>) {
        if self.network_busy {
            return;
        }
        let invite = self.invite_input.read(cx).as_str().trim().to_owned();
        if invite.is_empty() {
            self.sync_error = Some("Paste a shared list invite code first.".to_owned());
            cx.notify();
            return;
        }
        self.network_busy = true;
        self.sync_error = None;
        self.ticket_copied = false;
        self.sync_status = SyncStatus::ConnectingShared;
        let controller = Arc::clone(&self.controller);
        let persistence = self.persistence.clone();
        self._network_task = Some(cx.spawn(async move |this, cx| {
            let invite_for_task = invite.clone();
            let (result, save_error) = cx
                .background_spawn(async move {
                    let result = controller
                        .connect_shared_list(invite_for_task.clone())
                        .map_err(|error| error.to_string());
                    let save_error = if result.is_ok() {
                        persistence.and_then(|persistence| {
                            persistence.write_invite(&invite_for_task).err()
                        })
                    } else {
                        None
                    };
                    (result, save_error)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.network_busy = false;
                match result {
                    Ok(()) => {
                        app.shared_list_invite = Some(invite);
                        app.sync_status = SyncStatus::SharedList;
                        app.sync_error = save_error.map(|error| {
                            format!("Shared list connected, but the invite was not saved: {error}")
                        });
                    }
                    Err(message) => {
                        app.sync_status = if app.shared_list_invite.is_some() {
                            SyncStatus::SharedList
                        } else {
                            SyncStatus::Idle
                        };
                        app.sync_error = Some(message);
                    }
                }
                app.reconcile_sync_state();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn stop_sync(&mut self, _: &ClickEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.network_busy {
            return;
        }
        match self.controller.stop_sync() {
            Ok(()) => {
                self.sync_status = SyncStatus::Idle;
                self.sync_error = None;
            }
            Err(error) => {
                self.sync_error = Some(error.to_string());
            }
        }
        self.reconcile_sync_state();
        cx.notify();
    }

    fn copy_ticket(&mut self, ticket: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(ticket.to_owned()));
        self.ticket_copied = true;
        cx.notify();
    }

    fn status_badge(&self, label: &'static str, color: u32) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(theme::SPACE_1))
            .text_color(rgb(color))
            .text_size(px(theme::FONT_SIZE_XS))
            .font_family(theme::BODY_FONT)
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .size(px(6.0))
                    .rounded(px(theme::RADIUS_FULL))
                    .bg(rgb(color)),
            )
            .child(label)
    }

    fn focus_ring(theme: &Theme) -> impl FnOnce(gpui::StyleRefinement) -> gpui::StyleRefinement {
        let gap = rgb(theme.bg);
        let ring = rgb(theme.focus);
        move |style| {
            // 2px ring with a 2px gap, matching the design-system focus token.
            style
                .border_2()
                .border_color(gap)
                .ring(px(2.0))
                .ring_color(ring)
        }
    }
}

fn open_controller(
    invite: Option<&str>,
    snapshot: Option<Vec<u8>>,
    errors: &mut Vec<String>,
) -> (Arc<FfiGroceryApp>, bool) {
    if let Some(invite) = invite {
        match demo_ffi::open_shared_list_grocery_app(invite.to_owned(), snapshot.clone()) {
            Ok(controller) => return (controller, true),
            Err(error) => errors.push(format!("Shared list unavailable: {error}")),
        }
    }
    if let Some(controller) = open_local_controller(snapshot, errors) {
        return (controller, false);
    }
    (FfiGroceryApp::new(), false)
}

fn open_local_controller(
    snapshot: Option<Vec<u8>>,
    errors: &mut Vec<String>,
) -> Option<Arc<FfiGroceryApp>> {
    match demo_ffi::open_local_grocery_app(snapshot) {
        Ok(controller) => Some(controller),
        Err(error) => {
            errors.push(format!("Local snapshot unavailable: {error}"));
            None
        }
    }
}

impl Render for GroceryApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme::resolve(self.theme_mode, window);
        let item_count = self.items.len();
        let checked_count = self.items.iter().filter(|item| item.checked).count();
        let status_label = self.sync_status.label();
        let status_color = match self.sync_status {
            SyncStatus::Idle => theme.text_muted,
            SyncStatus::StartingHost | SyncStatus::Joining | SyncStatus::ConnectingShared => {
                theme.warning
            }
            SyncStatus::Hosting { .. } | SyncStatus::Joined | SyncStatus::SharedList => {
                theme.success
            }
        };
        let syncing_label = if self.syncing {
            "Syncing: yes"
        } else {
            "Syncing: no"
        };
        let sync_color = if self.syncing {
            theme.success
        } else {
            theme.text_muted
        };
        let host_disabled = self.network_busy;
        let stop_disabled =
            self.network_busy || (!self.syncing && !self.sync_status.is_connected());
        let join_disabled = self.network_busy;
        let connect_shared_disabled = self.network_busy;
        let shared_placeholder = if self.shared_list_invite.is_some() {
            "Paste a new invite code…"
        } else {
            "Paste a shared list invite…"
        };
        let linked_badge = self
            .shared_list_invite
            .as_ref()
            .map(|_| self.status_badge("Shared list linked", theme.success));
        let theme_label = match self.theme_mode {
            ThemeMode::System => "Theme: Auto",
            ThemeMode::Dark => "Theme: Dark",
            ThemeMode::Light => "Theme: Light",
        };

        let rows: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| item_row(index, item, item_count, &theme, cx))
            .collect();

        let input_border = if self.action_error.is_some() {
            theme.danger
        } else {
            theme.control
        };

        let add_button = action_button("add-button", "Add", ButtonKind::Primary, true, &theme)
            .on_click(cx.listener(|app, _: &ClickEvent, _window, cx| app.add_from_input(cx)));
        let join_button = action_button(
            "join-button",
            "Join",
            ButtonKind::Primary,
            !join_disabled,
            &theme,
        );
        let join_button = if join_disabled {
            join_button
        } else {
            join_button
                .on_click(cx.listener(|app, _: &ClickEvent, _window, cx| app.join_from_input(cx)))
        };
        let host_button = action_button(
            "host-button",
            "Host",
            ButtonKind::Secondary,
            !host_disabled,
            &theme,
        );
        let host_button = if host_disabled {
            host_button
        } else {
            host_button.on_click(cx.listener(GroceryApp::host))
        };
        let stop_button = action_button(
            "stop-button",
            "Stop sync",
            ButtonKind::Danger,
            !stop_disabled,
            &theme,
        );
        let stop_button = if stop_disabled {
            stop_button
        } else {
            stop_button.on_click(cx.listener(GroceryApp::stop_sync))
        };
        let connect_shared_button = action_button(
            "connect-shared-list",
            "Use shared list",
            ButtonKind::Primary,
            !connect_shared_disabled,
            &theme,
        );
        let connect_shared_button = if connect_shared_disabled {
            connect_shared_button
        } else {
            connect_shared_button.on_click(
                cx.listener(|app, _: &ClickEvent, _window, cx| app.connect_shared_list(cx)),
            )
        };
        let theme_button = action_button(
            "theme-toggle",
            theme_label,
            ButtonKind::Secondary,
            true,
            &theme,
        )
        .on_click(cx.listener(|app, _: &ClickEvent, _window, cx| app.cycle_theme(cx)));

        div()
            .key_context(APP_CONTEXT)
            .on_action(cx.listener(GroceryApp::submit_input))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(theme::SPACE_4))
            .p(px(theme::SPACE_5))
            .bg(rgb(theme.bg))
            .text_color(rgb(theme.text))
            .font_family(theme::BODY_FONT)
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(theme::SPACE_3))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(theme::SPACE_1))
                            .child(
                                div()
                                    .font_family(theme::DISPLAY_FONT)
                                    .text_size(px(theme::FONT_SIZE_2XL))
                                    .font_weight(FontWeight::BOLD)
                                    .child("groceries"),
                            )
                            .child(
                                div()
                                    .text_size(px(theme::FONT_SIZE_SM))
                                    .text_color(rgb(theme.text_muted))
                                    .child("A local-first, peer-to-peer shopping list."),
                            ),
                    )
                    .child(theme_button),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::SPACE_2))
                    .child(
                        text_input("new-item-input")
                            .state(self.item_input.downgrade())
                            .placeholder("Add a grocery item…")
                            .placeholder_color(rgb(theme.text_muted))
                            .caret_color(rgb_to_hsla(rgb(theme.text)))
                            .caret_blink_interval_500ms()
                            .flex_1()
                            .min_h_auto()
                            .whitespace_nowrap()
                            .font_family(theme::BODY_FONT)
                            .px(px(theme::SPACE_4))
                            .py(px(theme::SPACE_3))
                            .rounded(px(theme::RADIUS_MD))
                            .border_1()
                            .border_color(rgb(input_border))
                            .bg(rgb(theme.surface))
                            .shadow(theme::field_inset_shadow(&theme))
                            .focus_visible(Self::focus_ring(&theme)),
                    )
                    .child(add_button),
            )
            .when_some(self.action_error.as_ref(), |column, error| {
                column.child(error_bar(error, &theme))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_family(theme::DISPLAY_FONT)
                            .text_size(px(theme::FONT_SIZE_MD))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Items"),
                    )
                    .child(
                        div()
                            .text_size(px(theme::FONT_SIZE_XS))
                            .text_color(rgb(theme.text_muted))
                            .child(format!("{item_count} total · {checked_count} checked")),
                    ),
            )
            .child(
                div()
                    .id("item-list")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(rgb(theme.control))
                    .bg(rgb(theme.surface))
                    .when(item_count == 0, |list| {
                        list.child(
                            div()
                                .py(px(theme::SPACE_6))
                                .flex()
                                .justify_center()
                                .text_size(px(theme::FONT_SIZE_SM))
                                .text_color(rgb(theme.text_muted))
                                .child("Your list is empty. Add something above."),
                        )
                    })
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_3))
                    .p(px(theme::SPACE_4))
                    .rounded(px(theme::RADIUS_LG))
                    .border_1()
                    .border_color(rgb(theme.control))
                    .bg(rgb(theme.surface))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_2))
                            .child(
                                div()
                                    .font_family(theme::DISPLAY_FONT)
                                    .text_size(px(theme::FONT_SIZE_MD))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Sync"),
                            )
                            .child(self.status_badge(status_label, status_color))
                            .child(
                                div()
                                    .ml_auto()
                                    .text_size(px(theme::FONT_SIZE_XS))
                                    .text_color(rgb(sync_color))
                                    .child(syncing_label),
                            ),
                    )
                    .when_some(self.sync_error.as_ref(), |panel, error| {
                        panel.child(error_bar(error, &theme))
                    })
                    .when_some(self.storage_error.as_ref(), |panel, error| {
                        panel.child(error_bar(error, &theme))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_2))
                            .child(host_button)
                            .child(stop_button),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(theme::SPACE_2))
                            .p(px(theme::SPACE_3))
                            .rounded(px(theme::RADIUS_LG))
                            .border_1()
                            .border_color(rgb(theme.hairline))
                            .bg(rgb(theme.bg))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(theme::SPACE_2))
                                    .child(
                                        div()
                                            .font_family(theme::DISPLAY_FONT)
                                            .text_size(px(theme::FONT_SIZE_SM))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Shared list"),
                                    )
                                    .when_some(linked_badge, |row, badge| row.child(badge)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(theme::SPACE_2))
                                    .child(
                                        text_input("invite-input")
                                            .state(self.invite_input.downgrade())
                                            .placeholder(shared_placeholder)
                                            .placeholder_color(rgb(theme.text_muted))
                                            .caret_color(rgb_to_hsla(rgb(theme.text)))
                                            .caret_blink_interval_500ms()
                                            .flex_1()
                                            .min_h_auto()
                                            .whitespace_nowrap()
                                            .font_family(theme::BODY_FONT)
                                            .px(px(theme::SPACE_4))
                                            .py(px(theme::SPACE_3))
                                            .rounded(px(theme::RADIUS_MD))
                                            .border_1()
                                            .border_color(rgb(theme.control))
                                            .bg(rgb(theme.surface))
                                            .shadow(theme::field_inset_shadow(&theme))
                                            .focus_visible(Self::focus_ring(&theme)),
                                    )
                                    .child(connect_shared_button),
                            ),
                    )
                    .when_some(self.sync_status.ticket(), |panel, ticket| {
                        let ticket_owned = ticket.to_owned();
                        panel.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(theme::SPACE_2))
                                .p(px(theme::SPACE_3))
                                .rounded(px(theme::RADIUS_LG))
                                .border_1()
                                .border_color(rgb(theme.hairline))
                                .bg(rgb(theme.bg))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(theme::SPACE_2))
                                        .child(
                                            div()
                                                .text_size(px(theme::FONT_SIZE_XS))
                                                .text_color(rgb(theme.text_muted))
                                                .child("Share this ticket with the other peer"),
                                        )
                                        .child({
                                            let copy_label =
                                                if self.ticket_copied { "Copied" } else { "Copy" };
                                            action_button(
                                                "copy-ticket",
                                                copy_label,
                                                ButtonKind::Secondary,
                                                true,
                                                &theme,
                                            )
                                            .on_click(
                                                cx.listener(move |app, _, _, cx| {
                                                    app.copy_ticket(&ticket_owned, cx);
                                                }),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .id("host-ticket")
                                        .overflow_x_scroll()
                                        .font_family("monospace")
                                        .text_size(px(theme::FONT_SIZE_XS))
                                        .text_color(rgb(theme.text))
                                        .child(ticket.to_owned()),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::SPACE_2))
                            .child(
                                text_input("ticket-input")
                                    .state(self.ticket_input.downgrade())
                                    .placeholder("Paste a host ticket…")
                                    .placeholder_color(rgb(theme.text_muted))
                                    .caret_color(rgb_to_hsla(rgb(theme.text)))
                                    .caret_blink_interval_500ms()
                                    .flex_1()
                                    .min_h_auto()
                                    .whitespace_nowrap()
                                    .font_family(theme::BODY_FONT)
                                    .px(px(theme::SPACE_4))
                                    .py(px(theme::SPACE_3))
                                    .rounded(px(theme::RADIUS_MD))
                                    .border_1()
                                    .border_color(rgb(theme.control))
                                    .bg(rgb(theme.surface))
                                    .shadow(theme::field_inset_shadow(&theme))
                                    .focus_visible(Self::focus_ring(&theme)),
                            )
                            .child(join_button),
                    ),
            )
    }
}

fn item_row(
    index: usize,
    item: &GroceryItemRecord,
    total: usize,
    theme: &Theme,
    cx: &mut Context<GroceryApp>,
) -> impl IntoElement + use<> {
    let id = item.id.clone();
    let name = item.name.clone();
    let checked = item.checked;
    let can_move_up = index > 0;
    let can_move_down = index + 1 < total;

    let checkbox_id = id.clone();
    let checkbox = div()
        .id(format!("check-{checkbox_id}"))
        .size_5()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_MD))
        .border_2()
        .border_color(rgb(if checked {
            theme.primary
        } else {
            theme.control
        }))
        .bg(rgb(if checked {
            theme.primary
        } else {
            theme.surface
        }))
        .cursor_pointer()
        .when(checked, |checkbox| {
            checkbox
                .text_size(px(theme::FONT_SIZE_SM))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(theme.on_primary))
                .child("✓")
        })
        .on_click(cx.listener(move |app, _: &ClickEvent, _window, cx| {
            app.toggle_item(&checkbox_id, cx);
        }));

    let up_id = id.clone();
    let up_button = icon_button(format!("move-up-{id}"), "↑", can_move_up, theme);
    let up_button = if can_move_up {
        up_button.on_click(cx.listener(move |app, _: &ClickEvent, _window, cx| {
            app.move_item_by(&up_id, -1, cx);
        }))
    } else {
        up_button
    };

    let down_id = id.clone();
    let down_button = icon_button(format!("move-down-{id}"), "↓", can_move_down, theme);
    let down_button = if can_move_down {
        down_button.on_click(cx.listener(move |app, _: &ClickEvent, _window, cx| {
            app.move_item_by(&down_id, 1, cx);
        }))
    } else {
        down_button
    };

    let remove_id = id.clone();
    let remove_button = icon_button(format!("remove-{id}"), "×", true, theme);
    let remove_button =
        remove_button.on_click(cx.listener(move |app, _: &ClickEvent, _window, cx| {
            app.remove_item(&remove_id, cx);
        }));

    let label_id = id.clone();
    let label = div()
        .id(format!("item-label-{id}"))
        .flex_1()
        .min_w(px(0.))
        .truncate()
        .cursor_pointer()
        .font_family(theme::DISPLAY_FONT)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(theme::FONT_SIZE_MD))
        .when(checked, |label| {
            label
                .line_through()
                .text_color(rgb(theme.text_muted))
                .opacity(0.85)
        })
        .child(name)
        .on_click(cx.listener(move |app, _: &ClickEvent, _window, cx| {
            app.toggle_item(&label_id, cx);
        }));

    div()
        .id(format!("item-row-{id}"))
        .flex()
        .items_center()
        .gap(px(theme::SPACE_3))
        .px(px(theme::SPACE_4))
        .py(px(theme::SPACE_3))
        .border_b_1()
        .border_color(rgb(theme.hairline))
        .bg(rgb(if checked {
            theme.surface_pressed
        } else {
            theme.surface
        }))
        .hover(move |style| style.bg(rgb(theme.surface_hover)))
        .child(checkbox)
        .child(label)
        .child(up_button)
        .child(down_button)
        .child(remove_button)
        .with_animation(
            format!("item-row-anim-{id}"),
            Animation::new(Duration::from_millis(theme::DURATION_BASE_MS))
                .with_easing(theme::ease_standard),
            |row, delta| row.opacity(delta),
        )
}

fn action_button(
    id: impl Into<ElementId>,
    label: &'static str,
    kind: ButtonKind,
    enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let is_primary = kind == ButtonKind::Primary;
    let (background, hover_background, active_background, text_color, border_color) = match kind {
        ButtonKind::Primary => (
            theme.primary,
            theme.primary_hover,
            theme.primary_active,
            theme.on_primary,
            theme.primary,
        ),
        ButtonKind::Secondary => (
            theme.button_bg,
            theme.button_hover,
            theme.surface_pressed,
            theme.text,
            theme.control,
        ),
        ButtonKind::Danger => (
            theme.surface,
            theme.surface_hover,
            theme.surface_pressed,
            theme.danger,
            theme.danger,
        ),
    };
    let shadow = if is_primary {
        theme::shadow_halo(theme)
    } else {
        theme::shadow_ledge(theme)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(theme::SPACE_4))
        .py(px(theme::SPACE_3))
        .rounded(px(theme::RADIUS_MD))
        .border_1()
        .border_color(rgb(border_color))
        .bg(rgb(background))
        .shadow(shadow)
        .text_size(px(theme::FONT_SIZE_XS))
        .font_family(theme::BODY_FONT)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(text_color))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(hover_background)))
                .active(move |style| style.bg(rgb(active_background)))
        })
        .when(!enabled, |button| button.opacity(theme::DISABLED_OPACITY))
        .child(label)
}

fn icon_button(
    id: impl Into<ElementId>,
    label: &'static str,
    enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(theme::SPACE_6))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS_MD))
        .border_1()
        .border_color(rgb(theme.control))
        .bg(rgb(theme.button_bg))
        .shadow(theme::shadow_ledge(theme))
        .text_size(px(theme::FONT_SIZE_SM))
        .font_family(theme::BODY_FONT)
        .text_color(rgb(theme.text))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(theme.button_hover)))
                .active(move |style| style.bg(rgb(theme.surface_pressed)))
        })
        .when(!enabled, |button| button.opacity(theme::DISABLED_OPACITY))
        .child(label)
}

fn error_bar(message: &str, theme: &Theme) -> impl IntoElement + use<> {
    div()
        .w_full()
        .px(px(theme::SPACE_4))
        .py(px(theme::SPACE_3))
        .rounded(px(theme::RADIUS_LG))
        .border_1()
        .border_color(rgb(theme.danger))
        .bg(rgb(theme.surface))
        .text_size(px(theme::FONT_SIZE_SM))
        .text_color(rgb(theme.danger))
        .child(message.to_owned())
}

fn register_fonts(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(include_bytes!("../assets/fonts/LeagueSpartan.ttf").as_slice()),
            Cow::Borrowed(include_bytes!("../assets/fonts/IBMPlexSans.ttf").as_slice()),
        ])
        .expect("bundled League Spartan and IBM Plex Sans fonts are valid");
}

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(run);
}

fn run(cx: &mut App) {
    register_fonts(cx);
    cx.bind_keys(default_bindings().as_keybindings(Some(DEFAULT_INPUT_CONTEXT)));
    cx.bind_keys([KeyBinding::new("enter", SubmitInput, Some(APP_CONTEXT))]);

    let bounds = Bounds::centered(None, size(px(520.0), px(720.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("groceries".into()),
            ..Default::default()
        }),
        app_id: Some("groceries.desktop".to_owned()),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        cx.new(|cx| GroceryApp::new(window, cx))
    })
    .expect("the desktop window should open");
    cx.activate(true);
}
