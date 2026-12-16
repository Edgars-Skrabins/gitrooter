use crate::{Result, SecretToken};

pub trait TokenStore: Send + Sync {
    fn save(&self, account_id: u64, token: &SecretToken) -> Result<()>;
    fn load(&self) -> Result<Option<SecretToken>>;
    fn clear(&self) -> Result<()>;
}
