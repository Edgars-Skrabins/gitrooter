use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::document::{load_document, save_document};
use crate::{Error, Loaded, Result, StorePaths};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountAccess {
    Token { github_id: u64 },
    Ssh { key: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountEntry {
    pub id: Uuid,
    pub login: String,
    #[serde(default)]
    pub name: String,
    pub access: AccountAccess,
    #[serde(default)]
    pub refused: bool,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl AccountEntry {
    pub fn new(login: &str, name: &str, access: AccountAccess) -> Self {
        Self {
            id: Uuid::new_v4(),
            login: login.to_string(),
            name: name.to_string(),
            access,
            refused: false,
            extra: Map::new(),
        }
    }

    pub fn github_id(&self) -> Option<u64> {
        match &self.access {
            AccountAccess::Token { github_id } => Some(*github_id),
            AccountAccess::Ssh { .. } => None,
        }
    }

    pub fn ssh_key(&self) -> Option<&PathBuf> {
        match &self.access {
            AccountAccess::Ssh { key } => Some(key),
            AccountAccess::Token { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct AccountsDocument {
    default: Option<Uuid>,
    accounts: Vec<AccountEntry>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccountList {
    file: PathBuf,
    document: AccountsDocument,
}

impl AccountList {
    pub fn load(paths: &StorePaths) -> Result<Loaded<Self>> {
        let file = paths.accounts_file();
        let loaded = load_document::<AccountsDocument>(&file)?;
        Ok(loaded.map(|document| Self { file, document }))
    }

    pub fn is_saved(&self) -> bool {
        self.file.exists()
    }

    pub fn list(&self) -> &[AccountEntry] {
        &self.document.accounts
    }

    pub fn get(&self, id: Uuid) -> Option<&AccountEntry> {
        self.document.accounts.iter().find(|entry| entry.id == id)
    }

    pub fn default_account(&self) -> Option<&AccountEntry> {
        self.document
            .default
            .and_then(|id| self.get(id))
            .or_else(|| self.document.accounts.first())
    }

    pub fn add(&mut self, entry: AccountEntry) -> Result<Uuid> {
        self.update(|document| {
            if let Some(existing) = document
                .accounts
                .iter_mut()
                .find(|existing| existing.access == entry.access)
            {
                existing.login = entry.login;
                existing.name = entry.name;
                existing.refused = entry.refused;
                return Ok(existing.id);
            }
            let id = entry.id;
            document.default.get_or_insert(id);
            document.accounts.push(entry);
            Ok(id)
        })
    }

    pub fn set_default(&mut self, id: Uuid) -> Result<()> {
        self.update_entry(id, |_| {})?;
        self.update(|document| {
            document.default = Some(id);
            Ok(())
        })
    }

    pub fn remove(&mut self, id: Uuid) -> Result<AccountEntry> {
        self.update(|document| {
            let index = document
                .accounts
                .iter()
                .position(|entry| entry.id == id)
                .ok_or(Error::AccountNotFound(id))?;
            let removed = document.accounts.remove(index);
            if document.default == Some(id) {
                document.default = document.accounts.first().map(|entry| entry.id);
            }
            Ok(removed)
        })
    }

    pub fn update_entry(&mut self, id: Uuid, change: impl FnOnce(&mut AccountEntry)) -> Result<()> {
        self.update(|document| {
            let entry = document
                .accounts
                .iter_mut()
                .find(|entry| entry.id == id)
                .ok_or(Error::AccountNotFound(id))?;
            change(entry);
            Ok(())
        })
    }

    fn update<T>(&mut self, change: impl FnOnce(&mut AccountsDocument) -> Result<T>) -> Result<T> {
        let mut document = self.document.clone();
        let value = change(&mut document)?;
        if document != self.document || !self.is_saved() {
            save_document(&self.file, &document)?;
            self.document = document;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn list(dir: &TempDir) -> AccountList {
        let paths = StorePaths::new(dir.path(), dir.path());
        AccountList::load(&paths).unwrap().value
    }

    fn token(login: &str, github_id: u64) -> AccountEntry {
        AccountEntry::new(login, "", AccountAccess::Token { github_id })
    }

    #[test]
    fn accounts_are_kept_between_runs() {
        let dir = TempDir::new().unwrap();
        let mut accounts = list(&dir);
        assert!(!accounts.is_saved());
        let first = accounts.add(token("work", 1)).unwrap();
        let key = dir.path().join("id_ed25519");
        let second = accounts
            .add(AccountEntry::new("", "Home", AccountAccess::Ssh { key }))
            .unwrap();
        accounts.set_default(second).unwrap();
        let read = list(&dir);
        assert_eq!(read, accounts);
        assert_eq!(read.default_account().unwrap().id, second);
        assert_eq!(read.get(first).unwrap().github_id(), Some(1));
    }

    #[test]
    fn the_first_account_is_the_default_until_it_is_removed() {
        let dir = TempDir::new().unwrap();
        let mut accounts = list(&dir);
        let first = accounts.add(token("work", 1)).unwrap();
        let second = accounts.add(token("home", 2)).unwrap();
        assert_eq!(accounts.default_account().unwrap().id, first);
        accounts.remove(first).unwrap();
        assert_eq!(accounts.default_account().unwrap().id, second);
        assert!(matches!(
            accounts.set_default(first),
            Err(Error::AccountNotFound(_))
        ));
        accounts.remove(second).unwrap();
        assert!(accounts.default_account().is_none());
        assert!(list(&dir).is_saved());
    }

    #[test]
    fn a_new_token_updates_the_account_it_belongs_to() {
        let dir = TempDir::new().unwrap();
        let mut accounts = list(&dir);
        let first = accounts.add(token("old-name", 1)).unwrap();
        accounts
            .update_entry(first, |entry| entry.refused = true)
            .unwrap();
        assert_eq!(accounts.add(token("new-name", 1)).unwrap(), first);
        assert_eq!(accounts.list().len(), 1);
        assert_eq!(accounts.list()[0].login, "new-name");
        assert!(!accounts.list()[0].refused);
    }
}
