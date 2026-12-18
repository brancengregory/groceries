//! Shell-side persistence for the desktop app.
//!
//! The desktop shell keeps the CRDT snapshot and shared-list invite under a
//! single data directory so a restart can reopen the same list. Resolution
//! follows `GROCERIES_DATA_DIR`, then `$XDG_DATA_HOME/groceries`, then
//! `$HOME/.local/share/groceries`.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SNAPSHOT_FILE: &str = "snapshot.bin";
const INVITE_FILE: &str = "invite.txt";

/// Resolved persistence location for snapshot and invite files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Persistence {
    dir: PathBuf,
}

impl Persistence {
    /// Resolve the data directory from the process environment.
    pub fn from_env() -> Result<Self, String> {
        let dir = resolve_data_dir(
            env::var_os("GROCERIES_DATA_DIR"),
            env::var_os("XDG_DATA_HOME"),
            env::var_os("HOME"),
        )?;
        Ok(Self::new(dir))
    }

    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    #[must_use]
    pub fn snapshot_path(&self) -> PathBuf {
        self.dir.join(SNAPSHOT_FILE)
    }

    #[must_use]
    pub fn invite_path(&self) -> PathBuf {
        self.dir.join(INVITE_FILE)
    }

    /// Read the saved snapshot bytes, if any.
    pub fn read_snapshot(&self) -> Result<Option<Vec<u8>>, String> {
        read_optional(&self.snapshot_path())
    }

    /// Write snapshot bytes, creating the data directory when needed.
    pub fn write_snapshot(&self, bytes: &[u8]) -> Result<(), String> {
        write_atomic(&self.snapshot_path(), bytes)
    }

    /// Read the saved invite code, trimmed; blank files count as absent.
    pub fn read_invite(&self) -> Result<Option<String>, String> {
        let Some(bytes) = read_optional(&self.invite_path())? else {
            return Ok(None);
        };
        let text = String::from_utf8(bytes).map_err(|error| {
            format!(
                "invite file {} is not UTF-8: {error}",
                self.invite_path().display()
            )
        })?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            Ok(None)
        } else {
            Ok(Some(trimmed.to_owned()))
        }
    }

    /// Persist an invite code, trimming surrounding whitespace.
    pub fn write_invite(&self, invite: &str) -> Result<(), String> {
        write_atomic(&self.invite_path(), invite.trim().as_bytes())
    }
}

fn non_empty(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// Resolve the data directory from explicit environment values.
pub fn resolve_data_dir(
    groceries_data_dir: Option<OsString>,
    xdg_data_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, String> {
    if let Some(dir) = non_empty(groceries_data_dir) {
        return Ok(dir);
    }
    if let Some(dir) = non_empty(xdg_data_home) {
        return Ok(dir.join("groceries"));
    }
    if let Some(home) = non_empty(home) {
        return Ok(home.join(".local/share/groceries"));
    }
    Err(
        "could not determine data directory: set GROCERIES_DATA_DIR, XDG_DATA_HOME, or HOME"
            .to_owned(),
    )
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("could not read {}: {error}", path.display())),
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err(format!("invalid persistence path {}", path.display()));
    };
    fs::create_dir_all(parent)
        .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    let temp_path = path.with_extension("tmp");
    fs::write(&temp_path, bytes)
        .map_err(|error| format!("could not write {}: {error}", temp_path.display()))?;
    fs::rename(&temp_path, path)
        .map_err(|error| format!("could not replace {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        env::temp_dir().join(format!(
            "groceries-desktop-test-{}-{}-{name}",
            std::process::id(),
            id
        ))
    }

    #[test]
    fn resolve_prefers_groceries_data_dir() {
        let dir = resolve_data_dir(
            Some(OsString::from("/custom/data")),
            Some(OsString::from("/xdg")),
            Some(OsString::from("/home/me")),
        )
        .unwrap();
        assert_eq!(dir, PathBuf::from("/custom/data"));
    }

    #[test]
    fn resolve_falls_back_to_xdg_then_home() {
        let xdg = resolve_data_dir(
            None,
            Some(OsString::from("/xdg")),
            Some(OsString::from("/home/me")),
        )
        .unwrap();
        assert_eq!(xdg, PathBuf::from("/xdg/groceries"));

        let home = resolve_data_dir(
            Some(OsString::new()),
            Some(OsString::new()),
            Some(OsString::from("/home/me")),
        )
        .unwrap();
        assert_eq!(home, PathBuf::from("/home/me/.local/share/groceries"));
    }

    #[test]
    fn resolve_errors_without_any_location() {
        assert!(resolve_data_dir(None, None, None).is_err());
        assert!(resolve_data_dir(Some(OsString::new()), None, None).is_err());
    }

    #[test]
    fn snapshot_round_trip_creates_directory() {
        let dir = temp_dir("snapshot");
        let persistence = Persistence::new(dir.join("nested"));
        assert_eq!(persistence.read_snapshot().unwrap(), None);

        persistence.write_snapshot(&[1, 2, 3]).unwrap();
        assert_eq!(persistence.read_snapshot().unwrap(), Some(vec![1, 2, 3]));

        persistence.write_snapshot(&[]).unwrap();
        assert_eq!(persistence.read_snapshot().unwrap(), Some(Vec::new()));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn invite_round_trip_trims_and_ignores_blank() {
        let dir = temp_dir("invite");
        let persistence = Persistence::new(&dir);
        assert_eq!(persistence.read_invite().unwrap(), None);

        persistence
            .write_invite("  groceries-invite-v1:{\"a\":1}\n")
            .unwrap();
        assert_eq!(
            persistence.read_invite().unwrap(),
            Some("groceries-invite-v1:{\"a\":1}".to_owned())
        );

        fs::write(persistence.invite_path(), "   \n").unwrap();
        assert_eq!(persistence.read_invite().unwrap(), None);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn read_snapshot_errors_on_non_file_path() {
        let dir = temp_dir("error");
        fs::create_dir_all(dir.join("snapshot.bin")).unwrap();
        let persistence = Persistence::new(&dir);
        assert!(persistence.read_snapshot().is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
