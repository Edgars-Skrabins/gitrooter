use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use gitrooter_github::{Result, SecretToken, TokenStore};

#[derive(Debug, Default)]
pub struct MemoryTokenStore {
    tokens: Mutex<HashMap<u64, SecretToken>>,
}

impl MemoryTokenStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, SecretToken>> {
        self.tokens.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl TokenStore for MemoryTokenStore {
    fn save(&self, account_id: u64, token: &SecretToken) -> Result<()> {
        self.lock().insert(account_id, token.clone());
        Ok(())
    }

    fn load(&self, account_id: u64) -> Result<Option<SecretToken>> {
        Ok(self.lock().get(&account_id).cloned())
    }

    fn delete(&self, account_id: u64) -> Result<()> {
        self.lock().remove(&account_id);
        Ok(())
    }

    fn former_account(&self) -> Result<Option<u64>> {
        Ok(None)
    }
}
