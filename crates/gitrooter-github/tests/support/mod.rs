use std::sync::{Mutex, MutexGuard, PoisonError};

use gitrooter_github::{Result, SecretToken, TokenStore};

#[derive(Debug, Default)]
pub struct MemoryTokenStore {
    token: Mutex<Option<SecretToken>>,
}

impl MemoryTokenStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Option<SecretToken>> {
        self.token.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl TokenStore for MemoryTokenStore {
    fn save(&self, _account_id: u64, token: &SecretToken) -> Result<()> {
        *self.lock() = Some(token.clone());
        Ok(())
    }

    fn load(&self) -> Result<Option<SecretToken>> {
        Ok(self.lock().clone())
    }

    fn clear(&self) -> Result<()> {
        *self.lock() = None;
        Ok(())
    }
}
