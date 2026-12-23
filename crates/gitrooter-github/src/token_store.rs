use crate::{Result, SecretToken};

pub trait TokenStore: Send + Sync {
    fn save(&self, account_id: u64, token: &SecretToken) -> Result<()>;
    fn load(&self, account_id: u64) -> Result<Option<SecretToken>>;
    fn delete(&self, account_id: u64) -> Result<()>;
    fn former_account(&self) -> Result<Option<u64>>;
}
