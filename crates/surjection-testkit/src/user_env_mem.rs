//! In-memory user environment for tests (#58): tests never touch the real
//! `HKCU\Environment` or send a real `WM_SETTINGCHANGE`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use surjection_core::secrets::SecretValue;
use surjection_core::secrets::user_env::UserEnvBackend;
use surjection_core::{CoreError, ErrorCode};

/// What the fake was asked to do, in order (names only, never values).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserEnvEvent {
    Set(String),
    Remove(String),
    Broadcast,
}

/// Variables in a map keyed by upper-case name (Windows compares names
/// without case), plus the calls it received.
#[derive(Debug, Default)]
pub struct MemUserEnv {
    vars: Mutex<BTreeMap<String, (String, String)>>,
    events: Mutex<Vec<UserEnvEvent>>,
    /// `remove` fails (an undo that cannot run).
    failing_remove: AtomicBool,
    /// `broadcast` fails.
    failing_broadcast: AtomicBool,
}

impl MemUserEnv {
    /// Makes `remove` fail from now on.
    pub fn fail_remove(&self, failing: bool) {
        self.failing_remove.store(failing, Ordering::Relaxed);
    }

    /// Makes `broadcast` fail from now on.
    pub fn fail_broadcast(&self, failing: bool) {
        self.failing_broadcast.store(failing, Ordering::Relaxed);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MemUserEnv {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a variable as another program would (no event).
    pub fn insert(&self, name: &str, value: &str) {
        lock(&self.vars).insert(
            name.to_ascii_uppercase(),
            (name.to_owned(), value.to_owned()),
        );
    }

    /// The value, if set.
    pub fn peek(&self, name: &str) -> Option<String> {
        lock(&self.vars)
            .get(&name.to_ascii_uppercase())
            .map(|(_, value)| value.clone())
    }

    /// Deletes a variable as another program would (no event).
    pub fn remove_externally(&self, name: &str) {
        lock(&self.vars).remove(&name.to_ascii_uppercase());
    }

    pub fn events(&self) -> Vec<UserEnvEvent> {
        lock(&self.events).clone()
    }

    pub fn broadcasts(&self) -> usize {
        lock(&self.events)
            .iter()
            .filter(|event| **event == UserEnvEvent::Broadcast)
            .count()
    }
}

impl UserEnvBackend for MemUserEnv {
    fn name(&self) -> &str {
        "in-memory user environment"
    }

    fn get(&self, name: &str) -> Result<Option<SecretValue>, CoreError> {
        Ok(self.peek(name).map(SecretValue::new))
    }

    fn set(&self, name: &str, value: &SecretValue) -> Result<(), CoreError> {
        self.insert(name, value.expose());
        lock(&self.events).push(UserEnvEvent::Set(name.to_owned()));
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<bool, CoreError> {
        if self.failing_remove.load(Ordering::Relaxed) {
            return Err(CoreError::new(
                ErrorCode::IoError,
                "the fake refuses to delete",
            ));
        }
        let removed = lock(&self.vars)
            .remove(&name.to_ascii_uppercase())
            .is_some();
        lock(&self.events).push(UserEnvEvent::Remove(name.to_owned()));
        Ok(removed)
    }

    fn broadcast(&self) -> Result<(), CoreError> {
        if self.failing_broadcast.load(Ordering::Relaxed) {
            return Err(CoreError::new(
                ErrorCode::IoError,
                "the broadcast did not complete",
            ));
        }
        lock(&self.events).push(UserEnvEvent::Broadcast);
        Ok(())
    }
}
