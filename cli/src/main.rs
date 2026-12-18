//! Headless groceries peer and one-shot CLI.
//!
//! Every command opens a persistent Loro snapshot at `--data-file`, wires the
//! real Loro store and iroh transport into the UniFFI [`GroceryApp`]
//! controller, and persists the snapshot whenever the local or remote state
//! changes.

use std::fmt;
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

mod web;

use adapters::iroh::IrohTransportFactory;
use adapters::loro::LoroGroceryStore;
use clap::{Parser, Subcommand};
use demo_ffi::{GroceryApp, GroceryError, GroceryItemRecord, SharedListProfile};
use ports::{ChangeListener, GroceryStore, SyncSessionFactory};
use uuid::Uuid;

const DEFAULT_SNAPSHOT: &str = "groceries.snapshot";

/// Local-first P2P grocery list peer.
#[derive(Debug, Parser)]
#[command(name = "groceries", version, about)]
struct Cli {
    /// Path to the persistent Loro snapshot file.
    #[arg(
        long,
        global = true,
        env = "GROCERIES_SNAPSHOT",
        default_value = DEFAULT_SNAPSHOT,
        value_name = "PATH"
    )]
    data_file: PathBuf,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Host a sync session and stay online printing incoming updates.
    Host,
    /// Join a hosted peer using its ticket and stay online printing updates.
    Join {
        /// Ticket printed by a peer running `groceries host`.
        ticket: String,
    },
    /// Add an item to the list and exit.
    Add {
        /// Name of the grocery item.
        name: String,
    },
    /// Toggle an item's checked state and exit.
    Toggle {
        /// Id of the item to toggle.
        id: String,
    },
    /// Move an item to a zero-based position and exit.
    Move {
        /// Id of the item to move.
        id: String,
        /// Zero-based destination index.
        index: u32,
    },
    /// Remove an item from the list and exit.
    Remove {
        /// Id of the item to remove.
        id: String,
    },
    /// Print the current list and exit.
    List,
    /// Serve the web UI and act as the persistent shared-list anchor.
    Serve {
        /// Address to bind; use 0.0.0.0 so devices on the LAN can connect.
        #[arg(long, default_value = "0.0.0.0")]
        bind: String,
        /// TCP port for the web UI.
        #[arg(long, default_value_t = 8787)]
        port: u16,
        /// Require this passcode for the web UI (or set `GROCERIES_PASSCODE`).
        #[arg(long, env = "GROCERIES_PASSCODE", value_name = "CODE")]
        passcode: Option<String>,
        /// Override the persistent shared-list id stored beside the snapshot.
        #[arg(long, value_name = "ID")]
        list_id: Option<String>,
    },
    /// Print the shared-list invite code written by `groceries serve`.
    Invite,
}

#[derive(Debug)]
struct CliError(String);

impl fmt::Display for CliError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CliError {}

impl From<GroceryError> for CliError {
    fn from(error: GroceryError) -> Self {
        Self(error.to_string())
    }
}

struct Peer {
    store: Arc<LoroGroceryStore>,
    app: Arc<GroceryApp>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), CliError> {
    match cli.command {
        Command::Host => run_host(&cli.data_file),
        Command::Join { ticket } => run_join(&cli.data_file, &ticket),
        Command::List => run_list(&cli.data_file),
        Command::Add { name } => run_mutation(&cli.data_file, |app| app.add_item(name)),
        Command::Toggle { id } => run_mutation(&cli.data_file, |app| app.toggle_checked(id)),
        Command::Move { id, index } => run_mutation(&cli.data_file, |app| app.move_item(id, index)),
        Command::Remove { id } => run_mutation(&cli.data_file, |app| app.remove_item(id)),
        Command::Serve {
            bind,
            port,
            passcode,
            list_id,
        } => run_serve(&cli.data_file, &bind, port, passcode, list_id.as_deref()),
        Command::Invite => run_invite(&cli.data_file),
    }
}

fn sidecar_path(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn write_sidecar(path: &Path, content: &str) -> Result<(), CliError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError(format!(
                "could not create directory {}: {error}",
                parent.display()
            ))
        })?;
    }
    std::fs::write(path, format!("{content}\n"))
        .map_err(|error| CliError(format!("could not write {}: {error}", path.display())))
}

fn load_or_create_id(path: &Path, override_value: Option<&str>) -> Result<String, CliError> {
    if let Some(value) = override_value {
        let value = value.trim();
        if value.is_empty() {
            return Err(CliError("list id must not be empty".to_owned()));
        }
        write_sidecar(path, value)?;
        return Ok(value.to_owned());
    }
    if path.exists() {
        let content = std::fs::read_to_string(path)
            .map_err(|error| CliError(format!("could not read {}: {error}", path.display())))?;
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }
    let value = Uuid::new_v4().to_string();
    write_sidecar(path, &value)?;
    Ok(value)
}

fn open_peer(path: &Path) -> Result<Peer, CliError> {
    open_peer_with_factory(path, IrohTransportFactory::new())
}

fn open_peer_with_factory<F>(path: &Path, factory: F) -> Result<Peer, CliError>
where
    F: SyncSessionFactory + 'static,
{
    let store = if path.exists() {
        LoroGroceryStore::load_from_path(path).map_err(|error| {
            CliError(format!(
                "could not load snapshot {}: {error}",
                path.display()
            ))
        })?
    } else {
        LoroGroceryStore::new()
    };
    let store = Arc::new(store);
    let store_port: Arc<dyn GroceryStore> = store.clone();
    let app = GroceryApp::with_parts(store_port, Arc::new(factory));
    Ok(Peer { store, app })
}

fn save_snapshot(store: &LoroGroceryStore, path: &Path) -> Result<(), CliError> {
    store.save_to_path(path).map_err(|error| {
        CliError(format!(
            "could not save snapshot {}: {error}",
            path.display()
        ))
    })
}

/// Saves on every local or remote change and optionally announces updates.
fn subscribe_persistence(
    store: &Arc<LoroGroceryStore>,
    path: &Path,
    announce_updates: bool,
) -> Result<(), CliError> {
    let weak = Arc::downgrade(store);
    let path = path.to_path_buf();
    let listener: ChangeListener = Arc::new(move || {
        let Some(store) = weak.upgrade() else {
            return;
        };
        if let Err(error) = store.save_to_path(&path) {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(
                stderr,
                "error: could not save snapshot {}: {error}",
                path.display()
            );
        }
        if !announce_updates {
            return;
        }
        match store.list_items() {
            Ok(items) => {
                let records: Vec<GroceryItemRecord> =
                    items.into_iter().map(GroceryItemRecord::from).collect();
                let mut stdout = std::io::stdout().lock();
                let _ = writeln!(stdout, "List updated:");
                let _ = write!(stdout, "{}", format_items(&records));
                let _ = stdout.flush();
            }
            Err(error) => {
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(stderr, "error: could not read items: {error}");
            }
        }
    });
    store
        .subscribe(listener)
        .map(|_| ())
        .map_err(|error| CliError(format!("could not subscribe to store changes: {error}")))
}

fn run_list(path: &Path) -> Result<(), CliError> {
    let peer = open_peer(path)?;
    let items = peer.app.list_items()?;
    print_items(&items);
    Ok(())
}

fn run_mutation<F>(path: &Path, apply: F) -> Result<(), CliError>
where
    F: FnOnce(&GroceryApp) -> Result<(), GroceryError>,
{
    let peer = open_peer(path)?;
    apply(&peer.app)?;
    save_snapshot(&peer.store, path)?;
    let items = peer.app.list_items()?;
    print_items(&items);
    Ok(())
}

fn run_host(path: &Path) -> Result<(), CliError> {
    let peer = open_peer(path)?;
    save_snapshot(&peer.store, path)?;
    subscribe_persistence(&peer.store, path, true)?;
    let ticket = peer
        .app
        .start_host()
        .map_err(|error| CliError(format!("could not host session: {error}")))?;
    print_host_ticket(&ticket);
    let items = peer.app.list_items()?;
    print_items(&items);
    wait_forever()
}

fn run_join(path: &Path, ticket: &str) -> Result<(), CliError> {
    let peer = open_peer(path)?;
    save_snapshot(&peer.store, path)?;
    subscribe_persistence(&peer.store, path, true)?;
    peer.app
        .join_session(ticket.to_owned())
        .map_err(|error| CliError(format!("could not join session: {error}")))?;
    {
        let mut stdout = std::io::stdout().lock();
        let _ = writeln!(stdout, "Joined sync session.");
        let _ = stdout.flush();
    }
    let items = peer.app.list_items()?;
    print_items(&items);
    wait_forever()
}

fn wait_forever() -> ! {
    loop {
        std::thread::park();
    }
}

fn run_invite(path: &Path) -> Result<(), CliError> {
    let invite_path = sidecar_path(path, ".invite");
    let invite = match std::fs::read_to_string(&invite_path) {
        Ok(invite) => invite,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(CliError(format!(
                "no invite file at {}; run `groceries serve` first",
                invite_path.display()
            )));
        }
        Err(error) => {
            return Err(CliError(format!(
                "could not read invite {}: {error}",
                invite_path.display()
            )));
        }
    };
    let trimmed = invite.trim();
    if trimmed.is_empty() {
        return Err(CliError(format!(
            "invite file {} is empty",
            invite_path.display()
        )));
    }
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{trimmed}");
    let _ = stdout.flush();
    Ok(())
}

fn run_serve(
    path: &Path,
    bind: &str,
    port: u16,
    passcode: Option<String>,
    list_id_override: Option<&str>,
) -> Result<(), CliError> {
    let identity_path = sidecar_path(path, ".identity");
    let factory = IrohTransportFactory::with_identity(&identity_path).map_err(|error| {
        CliError(format!(
            "could not open iroh identity {}: {error}",
            identity_path.display()
        ))
    })?;
    let peer = open_peer_with_factory(path, factory)?;
    save_snapshot(&peer.store, path)?;
    subscribe_persistence(&peer.store, path, false)?;

    let (events, _) = tokio::sync::broadcast::channel(64);
    let events_for_store = events.clone();
    peer.store
        .subscribe(Arc::new(move || {
            let _ = events_for_store.send(());
        }))
        .map_err(|error| CliError(format!("could not subscribe web updates: {error}")))?;

    let list_id_path = sidecar_path(path, ".list-id");
    let secret_path = sidecar_path(path, ".secret");
    let list_id = load_or_create_id(&list_id_path, list_id_override)?;
    let secret = load_or_create_id(&secret_path, None)?;

    let ticket = peer
        .app
        .start_host()
        .map_err(|error| CliError(format!("could not start shared-list hub: {error}")))?;
    let invite = demo_ffi::create_invite_code(SharedListProfile {
        list_id,
        secret,
        anchor_ticket: ticket,
    })?;
    let invite_path = sidecar_path(path, ".invite");
    write_sidecar(&invite_path, &invite)?;
    {
        let mut stdout = std::io::stdout().lock();
        let _ = writeln!(stdout, "Invite: {invite}");
        let _ = writeln!(stdout, "Invite saved to {}", invite_path.display());
        let _ = stdout.flush();
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| CliError(format!("could not start web runtime: {error}")))?;
    runtime
        .block_on(web::serve(
            bind.to_owned(),
            port,
            Arc::clone(&peer.app),
            events,
            Some(invite),
            passcode,
        ))
        .map_err(CliError)
}

fn print_host_ticket(ticket: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "Hosting groceries list.");
    let _ = writeln!(stdout, "Ticket: {ticket}");
    let _ = writeln!(
        stdout,
        "Share the ticket with a peer running `groceries join`."
    );
    let _ = stdout.flush();
}

fn print_items(items: &[GroceryItemRecord]) {
    let mut stdout = std::io::stdout().lock();
    let _ = write!(stdout, "{}", format_items(items));
    let _ = stdout.flush();
}

fn format_items(items: &[GroceryItemRecord]) -> String {
    if items.is_empty() {
        return "(no items)\n".to_owned();
    }
    let mut output = String::new();
    for item in items {
        let mark = if item.checked { 'x' } else { ' ' };
        let _ = writeln!(
            output,
            "{}. [{}] {} (id: {})",
            item.order, mark, item.name, item.id
        );
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(order: u32, name: &str, checked: bool, id: &str) -> GroceryItemRecord {
        GroceryItemRecord {
            id: id.to_owned(),
            name: name.to_owned(),
            checked,
            order,
        }
    }

    #[test]
    fn format_items_shows_order_checked_state_name_and_id() {
        let items = vec![
            record(0, "Milk", false, "milk-id"),
            record(1, "Bread", true, "bread-id"),
        ];
        assert_eq!(
            format_items(&items),
            "0. [ ] Milk (id: milk-id)\n1. [x] Bread (id: bread-id)\n"
        );
    }

    #[test]
    fn format_items_handles_empty_list() {
        assert_eq!(format_items(&[]), "(no items)\n");
    }

    #[test]
    fn cli_parses_add_with_explicit_data_file() {
        let cli = Cli::try_parse_from([
            "groceries",
            "--data-file",
            "/tmp/opencode/test.snapshot",
            "add",
            "Oat milk",
        ])
        .expect("valid add invocation");
        assert_eq!(cli.data_file, PathBuf::from("/tmp/opencode/test.snapshot"));
        assert!(matches!(
            cli.command,
            Command::Add { ref name } if name == "Oat milk"
        ));
    }

    #[test]
    fn cli_parses_move_and_global_data_file_after_subcommand() {
        let cli = Cli::try_parse_from([
            "groceries",
            "move",
            "milk-id",
            "2",
            "--data-file",
            "/tmp/opencode/other.snapshot",
        ])
        .expect("valid move invocation");
        assert_eq!(cli.data_file, PathBuf::from("/tmp/opencode/other.snapshot"));
        assert!(matches!(
            cli.command,
            Command::Move {
                ref id,
                index: 2
            } if id == "milk-id"
        ));
    }

    #[test]
    fn cli_parses_join_ticket() {
        let cli = Cli::try_parse_from([
            "groceries",
            "--data-file",
            "/tmp/opencode/join.snapshot",
            "join",
            "groceries-ticket-v1:{}",
        ])
        .expect("valid join invocation");
        assert!(matches!(
            cli.command,
            Command::Join { ref ticket } if ticket == "groceries-ticket-v1:{}"
        ));
    }

    #[test]
    fn cli_parses_serve_passcode_and_list_id() {
        let cli = Cli::try_parse_from([
            "groceries",
            "serve",
            "--bind",
            "127.0.0.1",
            "--port",
            "8901",
            "--passcode",
            "secret",
            "--list-id",
            "list-123",
        ])
        .expect("valid serve invocation");
        assert!(matches!(
            cli.command,
            Command::Serve {
                ref bind,
                port: 8901,
                passcode: Some(ref passcode),
                list_id: Some(ref list_id),
            } if bind == "127.0.0.1" && passcode == "secret" && list_id == "list-123"
        ));
    }

    #[test]
    fn cli_parses_invite_subcommand() {
        let cli = Cli::try_parse_from([
            "groceries",
            "--data-file",
            "/tmp/opencode/invite.snapshot",
            "invite",
        ])
        .expect("valid invite invocation");
        assert!(matches!(cli.command, Command::Invite));
    }

    #[test]
    fn sidecar_path_appends_suffix() {
        assert_eq!(
            sidecar_path(Path::new("/tmp/opencode/list.snapshot"), ".invite"),
            PathBuf::from("/tmp/opencode/list.snapshot.invite")
        );
    }
}
