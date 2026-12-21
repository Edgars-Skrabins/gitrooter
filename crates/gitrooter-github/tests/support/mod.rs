use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::{Result, SecretToken, TokenStore};

#[derive(Debug, Default)]
pub struct MemoryTokenStore {
    entry: Mutex<Option<(u64, SecretToken)>>,
}

impl MemoryTokenStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_account_id(&self) -> Option<u64> {
        self.lock().as_ref().map(|(account_id, _)| *account_id)
    }

    fn lock(&self) -> MutexGuard<'_, Option<(u64, SecretToken)>> {
        self.entry.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl TokenStore for MemoryTokenStore {
    fn save(&self, account_id: u64, token: &SecretToken) -> Result<()> {
        *self.lock() = Some((account_id, token.clone()));
        Ok(())
    }

    fn load(&self) -> Result<Option<SecretToken>> {
        Ok(self.lock().as_ref().map(|(_, token)| token.clone()))
    }

    fn clear(&self) -> Result<()> {
        *self.lock() = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_empty() {
        let store = MemoryTokenStore::new();
        assert!(store.load().unwrap().is_none());
        assert_eq!(store.active_account_id(), None);
    }

    #[test]
    fn save_then_load_returns_token() {
        let store = MemoryTokenStore::new();
        store
            .save(42, &SecretToken::new("gho_one".to_string()))
            .unwrap();
        assert_eq!(store.load().unwrap().unwrap().expose(), "gho_one");
        assert_eq!(store.active_account_id(), Some(42));
    }

    #[test]
    fn save_replaces_active_account() {
        let store = MemoryTokenStore::new();
        store
            .save(1, &SecretToken::new("gho_one".to_string()))
            .unwrap();
        store
            .save(2, &SecretToken::new("gho_two".to_string()))
            .unwrap();
        assert_eq!(store.load().unwrap().unwrap().expose(), "gho_two");
        assert_eq!(store.active_account_id(), Some(2));
    }

    #[test]
    fn clear_removes_token() {
        let store = MemoryTokenStore::new();
        store
            .save(42, &SecretToken::new("gho_one".to_string()))
            .unwrap();
        store.clear().unwrap();
        assert!(store.load().unwrap().is_none());
        assert_eq!(store.active_account_id(), None);
    }
}
