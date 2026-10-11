//! Encryption of the sync folder with age (age-encryption.org/v1). One random key per folder,
//! stored in the folder locked with the passphrase; each device unlocks it once and keeps it.
//! Every other file is encrypted to that key: fast, and authenticated, so a damaged or half-synced
//! file is refused, never misread. With the passphrase, the `age` tool reads every file.

use std::fmt;

use age::secrecy::{ExposeSecret, SecretString};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    /// The passphrase doesn't unlock the folder's key.
    WrongPassphrase,
    /// A file that doesn't decrypt (damaged, or not fully synced yet).
    Unreadable,
    Invalid(String),
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CryptoError::WrongPassphrase => write!(f, "That passphrase doesn't unlock this folder"),
            CryptoError::Unreadable => write!(f, "a file couldn't be read"),
            CryptoError::Invalid(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for CryptoError {}

/// The folder's key.
pub struct FolderKey {
    identity: age::x25519::Identity,
}

impl FolderKey {
    pub fn generate() -> FolderKey {
        FolderKey { identity: age::x25519::Identity::generate() }
    }

    /// The key locked with `passphrase`: the contents of `key.age`.
    pub fn lock(&self, passphrase: &str) -> Result<Vec<u8>, CryptoError> {
        let recipient = age::scrypt::Recipient::new(SecretString::from(passphrase.to_string()));
        age::encrypt(&recipient, self.to_secret().as_bytes()).map_err(|e| CryptoError::Invalid(e.to_string()))
    }

    pub fn unlock(locked: &[u8], passphrase: &str) -> Result<FolderKey, CryptoError> {
        let identity = age::scrypt::Identity::new(SecretString::from(passphrase.to_string()));
        let secret = age::decrypt(&identity, locked).map_err(|_| CryptoError::WrongPassphrase)?;
        FolderKey::from_secret(std::str::from_utf8(&secret).map_err(|_| CryptoError::WrongPassphrase)?)
    }

    pub fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, CryptoError> {
        age::encrypt(&self.identity.to_public(), plain).map_err(|e| CryptoError::Invalid(e.to_string()))
    }

    pub fn decrypt(&self, encrypted: &[u8]) -> Result<Vec<u8>, CryptoError> {
        age::decrypt(&self.identity, encrypted).map_err(|_| CryptoError::Unreadable)
    }

    /// The key as text, for the device's own key file.
    pub fn to_secret(&self) -> String {
        self.identity.to_string().expose_secret().to_string()
    }

    pub fn from_secret(text: &str) -> Result<FolderKey, CryptoError> {
        let identity = text.trim().parse().map_err(|e: &str| CryptoError::Invalid(format!("not a key: {e}")))?;
        Ok(FolderKey { identity })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_unlocks_only_with_its_passphrase() {
        let key = FolderKey::generate();
        let locked = key.lock("correct horse").unwrap();
        let again = FolderKey::unlock(&locked, "correct horse").unwrap();
        assert_eq!(again.to_secret(), key.to_secret());
        assert_eq!(FolderKey::unlock(&locked, "wrong").err(), Some(CryptoError::WrongPassphrase));
        assert_eq!(FolderKey::from_secret(&key.to_secret()).unwrap().to_secret(), key.to_secret());
    }

    #[test]
    fn files_decrypt_with_the_key() {
        let key = FolderKey::generate();
        let encrypted = key.encrypt("{\"title\":\"Call mom\"}".as_bytes()).unwrap();
        assert_ne!(encrypted, b"{\"title\":\"Call mom\"}".to_vec());
        assert_eq!(key.decrypt(&encrypted).unwrap(), b"{\"title\":\"Call mom\"}".to_vec());
        assert_eq!(FolderKey::generate().decrypt(&encrypted).err(), Some(CryptoError::Unreadable), "another folder's key");
    }

    #[test]
    fn truncated_file_is_rejected() {
        let key = FolderKey::generate();
        let encrypted = key.encrypt(&vec![b'x'; 70_000]).unwrap();
        for cut in [encrypted.len() - 1, encrypted.len() / 2, 40] {
            assert_eq!(key.decrypt(&encrypted[..cut]).err(), Some(CryptoError::Unreadable), "cut at {cut}");
        }
    }

    #[test]
    fn files_open_with_the_age_format() {
        let key = FolderKey::generate();
        let encrypted = key.encrypt(b"hello").unwrap();
        assert!(encrypted.starts_with(b"age-encryption.org/v1\n"));
        assert!(key.to_secret().starts_with("AGE-SECRET-KEY-1"));
        assert!(key.lock("pass").unwrap().starts_with(b"age-encryption.org/v1\n"));
    }
}
