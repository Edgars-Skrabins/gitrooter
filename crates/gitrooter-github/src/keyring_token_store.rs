use keyring::Entry;

use crate::{Error, Result, SecretToken, TokenStore};

const SERVICE: &str = "gitrooter";
const FORMER_ACCOUNT_USER: &str = "github:active";

#[derive(Debug, Default)]
pub struct KeyringTokenStore;

impl KeyringTokenStore {
    pub fn new() -> Self {
        Self
    }

    fn token_entry(account_id: u64) -> Result<Entry> {
        Entry::new(SERVICE, &token_user(account_id)).map_err(keychain_error)
    }
}

impl TokenStore for KeyringTokenStore {
    fn save(&self, account_id: u64, token: &SecretToken) -> Result<()> {
        Self::token_entry(account_id)?
            .set_password(token.expose())
            .map_err(keychain_error)
    }

    fn load(&self, account_id: u64) -> Result<Option<SecretToken>> {
        match Self::token_entry(account_id)?.get_password() {
            Ok(value) => Ok(Some(SecretToken::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(keychain_error(err)),
        }
    }

    fn delete(&self, account_id: u64) -> Result<()> {
        ignore_missing(Self::token_entry(account_id)?.delete_credential())
    }

    fn former_account(&self) -> Result<Option<u64>> {
        let entry = Entry::new(SERVICE, FORMER_ACCOUNT_USER).map_err(keychain_error)?;
        match entry.get_password() {
            Ok(value) => Ok(value.parse().ok()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(keychain_error(err)),
        }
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
