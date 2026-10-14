//! What the phone gives the core: the folder the person picked (through Android's document API)
//! and a safe for this device's folder key (Android's key store). Kotlin implements both traits;
//! the adapters here turn them into the core's `Storage` and `KeySafe`.

use std::io;
use std::path::Path;
use std::sync::Arc;

use omatodo_core::sync::storage::{Entry, KeySafe as CoreKeySafe, Storage};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum StorageError {
    NotFound,
    Failed { reason: String },
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::NotFound => write!(f, "not found"),
            StorageError::Failed { reason } => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for StorageError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> StorageError {
        StorageError::Failed { reason: e.reason }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FolderEntry {
    pub name: String,
    pub is_dir: bool,
    /// When it was last written (Unix ms), if the folder says.
    pub modified_ms: Option<i64>,
}

/// The folder the person picked. Paths are relative to it (`omatodo-sync/devices/…`), `/`-separated.
#[uniffi::export(with_foreign)]
pub trait FolderStorage: Send + Sync {
    /// The entries of a folder; none when it doesn't exist.
    fn list(&self, dir: String) -> Result<Vec<FolderEntry>, StorageError>;
    fn read(&self, path: String) -> Result<Vec<u8>, StorageError>;
    /// Writes a whole file, making its folders: never a part of one.
    fn write(&self, path: String, bytes: Vec<u8>) -> Result<(), StorageError>;
    fn make_dir(&self, dir: String) -> Result<(), StorageError>;
    /// Removes a file; a missing one is fine.
    fn remove(&self, path: String) -> Result<(), StorageError>;
    /// Removes a folder and everything in it; a missing one is fine.
    fn remove_dir(&self, dir: String) -> Result<(), StorageError>;
    fn is_dir(&self, path: String) -> bool;
}

/// This device's folder key, kept by the phone.
#[uniffi::export(with_foreign)]
pub trait KeySafe: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, secret: String) -> Result<(), StorageError>;
    /// Forgets the key; nothing to forget is fine.
    fn forget(&self) -> Result<(), StorageError>;
}

fn text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn io_error(e: StorageError) -> io::Error {
    match e {
        StorageError::NotFound => io::ErrorKind::NotFound.into(),
        StorageError::Failed { reason } => io::Error::other(reason),
    }
}

pub(crate) struct ForeignStorage(pub Arc<dyn FolderStorage>);

impl Storage for ForeignStorage {
    fn list(&self, dir: &Path) -> io::Result<Vec<Entry>> {
        let entries = self.0.list(text(dir)).map_err(io_error)?;
        Ok(entries.into_iter().map(|e| Entry { name: e.name, is_dir: e.is_dir, modified_ms: e.modified_ms }).collect())
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.0.read(text(path)).map_err(io_error)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.0.write(text(path), bytes.to_vec()).map_err(io_error)
    }

    fn make_dir(&self, dir: &Path) -> io::Result<()> {
        self.0.make_dir(text(dir)).map_err(io_error)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.0.remove(text(path)).map_err(io_error)
    }

    fn remove_dir(&self, dir: &Path) -> io::Result<()> {
        self.0.remove_dir(text(dir)).map_err(io_error)
    }

    fn is_dir(&self, path: &Path) -> bool {
        self.0.is_dir(text(path))
    }
}

pub(crate) struct ForeignKeySafe(pub Arc<dyn KeySafe>);

impl CoreKeySafe for ForeignKeySafe {
    fn load(&self) -> Option<String> {
        self.0.load()
    }

    fn save(&self, secret: &str) -> anyhow::Result<()> {
        Ok(self.0.save(secret.to_string())?)
    }

    fn forget(&self) -> anyhow::Result<()> {
        Ok(self.0.forget()?)
    }
}
