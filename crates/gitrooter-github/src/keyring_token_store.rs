use keyring::Entry;

use crate::{Error, Result, SecretToken, TokenStore};

const SERVICE: &str = "gitrooter";
const ACTIVE_ACCOUNT_USER: &str = "github:active";

#[derive(Debug, Default)]
pub struct KeyringTokenStore;

impl KeyringTokenStore {
    pub fn new() -> Self {
        Self
    }

    fn active_account_entry() -> Result<Entry> {
        Entry::new(SERVICE, ACTIVE_ACCOUNT_USER).map_err(keychain_error)
    }

    fn token_entry(account_id: u64) -> Result<Entry> {
        Entry::new(SERVICE, &token_user(account_id)).map_err(keychain_error)
    }

    fn active_account_id() -> Result<Option<u64>> {
        match Self::active_account_entry()?.get_password() {
            Ok(value) => Ok(value.parse().ok()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(keychain_error(err)),
        }
    }
}

impl TokenStore for KeyringTokenStore {
    fn save(&self, account_id: u64, token: &SecretToken) -> Result<()> {
        Self::token_entry(account_id)?
            .set_password(token.expose())
            .map_err(keychain_error)?;
        Self::active_account_entry()?
            .set_password(&account_id.to_string())
            .map_err(keychain_error)
    }

    fn load(&self) -> Result<Option<SecretToken>> {
        let Some(account_id) = Self::active_account_id()? else {
            return Ok(None);
        };
        match Self::token_entry(account_id)?.get_password() {
            Ok(value) => Ok(Some(SecretToken::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(keychain_error(err)),
        }
    }

    fn clear(&self) -> Result<()> {
        if let Some(account_id) = Self::active_account_id()? {
            ignore_missing(Self::token_entry(account_id)?.delete_credential())?;
        }
        ignore_missing(Self::active_account_entry()?.delete_credential())
    }
}

fn token_user(account_id: u64) -> String {
    format!("github:{account_id}")
}

fn ignore_missing(result: keyring::Result<()>) -> Result<()> {
    match result {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(keychain_error(err)),
    }
}

fn keychain_error(err: keyring::Error) -> Error {
    Error::Keychain(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_user_uses_account_id() {
        assert_eq!(token_user(583231), "github:583231");
    }
}
