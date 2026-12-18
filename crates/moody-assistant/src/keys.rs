//! Where a connection's key is kept: the system's keychain, under *Moody* and the
//! connection's id. A test keeps them in memory, so that no test touches the user's
//! keychain.
//!
//! macOS asks the user before it gives a key out, so a key is read only when it is sent
//! (`Remembered`): what Settings shows of it is what was last kept or sent, never a read.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub trait Keys: Send + Sync {
    /// The key of the connection `id`; none kept is `Ok(None)`.
    fn get(&self, id: &str) -> Result<Option<String>, String>;
    fn set(&self, id: &str, key: &str) -> Result<(), String>;
    /// Takes it away; none kept is no failure.
    fn remove(&self, id: &str) -> Result<(), String>;
    /// What is known of the key without asking for it: `None` when it was never read.
    fn known(&self, _id: &str) -> Option<Option<String>> {
        None
    }
}

/// The system's keychain.
pub struct Keychain;

const SERVICE: &str = "Moody";

fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &format!("assistant {id}")).map_err(|err| format!("The keychain cannot be used: {err}"))
}

impl Keys for Keychain {
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        match entry(id)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(format!("The keychain did not give the key: {err}")),
        }
    }

    fn set(&self, id: &str, key: &str) -> Result<(), String> {
        entry(id)?.set_password(key).map_err(|err| format!("The keychain did not keep the key: {err}"))
    }

    fn remove(&self, id: &str) -> Result<(), String> {
        match entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(format!("The keychain did not let go of the key: {err}")),
        }
    }
}

/// Keys kept for as long as it lives: the tests' keychain. It counts the reads, as the
/// user would count the keychain's prompts.
#[derive(Default)]
pub struct MemoryKeys {
    keys: Mutex<HashMap<String, String>>,
    reads: AtomicUsize,
}

impl MemoryKeys {
    /// How many times a key was asked for.
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }
}

impl Keys for MemoryKeys {
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Ok(self.keys.lock().map_err(|_| "poisoned")?.get(id).cloned())
    }

    fn set(&self, id: &str, key: &str) -> Result<(), String> {
        self.keys.lock().map_err(|_| "poisoned")?.insert(id.into(), key.into());
        Ok(())
    }

    fn remove(&self, id: &str) -> Result<(), String> {
        self.keys.lock().map_err(|_| "poisoned")?.remove(id);
        Ok(())
    }
}

/// Keys that are read once and then remembered, with what was kept or taken away since:
/// the keychain asks at most once a run, and only when a key is sent.
pub struct Remembered {
    keys: Arc<dyn Keys>,
    known: Mutex<HashMap<String, Option<String>>>,
}

impl Remembered {
    pub fn new(keys: Arc<dyn Keys>) -> Self {
        Remembered { keys, known: Mutex::new(HashMap::new()) }
    }

    fn note(&self, id: &str, key: Option<String>) {
        if let Ok(mut known) = self.known.lock() {
            known.insert(id.into(), key);
        }
    }
}

impl Keys for Remembered {
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        if let Some(key) = self.known(id) {
            return Ok(key);
        }
        let key = self.keys.get(id)?;
        self.note(id, key.clone());
        Ok(key)
    }

    fn set(&self, id: &str, key: &str) -> Result<(), String> {
        self.keys.set(id, key)?;
        self.note(id, Some(key.into()));
        Ok(())
    }

    fn remove(&self, id: &str) -> Result<(), String> {
        self.keys.remove(id)?;
        self.note(id, None);
        Ok(())
    }

    fn known(&self, id: &str) -> Option<Option<String>> {
        self.known.lock().ok()?.get(id).cloned()
    }
}

/// A key as it is shown: dots and its last four characters.
pub fn shown(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let last: String = chars[chars.len().saturating_sub(4)..].iter().collect();
    format!("••••{last}")
}
