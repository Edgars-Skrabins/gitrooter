use std::path::Path;

use crate::ssh_key::{ssh_command, uses_only_a_key};
use crate::text::lossy;
use crate::{Error, Repository, Result};

const NAME: &str = "user.name";
const EMAIL: &str = "user.email";
const SSH_COMMAND: &str = "core.sshCommand";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

impl Repository {
    pub fn global_identity(&self) -> Result<Identity> {
        Ok(Identity {
            name: self.global_value(NAME)?,
            email: self.global_value(EMAIL)?,
        })
    }

    pub fn save_global_identity(&self, identity: &Identity) -> Result<()> {
        for (key, value) in [(NAME, &identity.name), (EMAIL, &identity.email)] {
            self.write_git(["config", "--global", "--replace-all", "--", key, value])?;
        }
        self.check_identity()
    }

    pub fn own_identity(&self) -> Result<Identity> {
        Ok(Identity {
            name: self.own_value(NAME)?.unwrap_or_default(),
            email: self.own_value(EMAIL)?.unwrap_or_default(),
        })
    }

    pub fn save_own_identity(&self, identity: &Identity) -> Result<()> {
        for (key, value) in [(NAME, &identity.name), (EMAIL, &identity.email)] {
            self.set_own_value(key, Some(value.as_str()).filter(|value| !value.is_empty()))?;
        }
        Ok(())
    }

    pub fn save_own_ssh_key(&self, key: Option<&Path>) -> Result<bool> {
        let current = self.own_value(SSH_COMMAND)?;
        if current
            .as_deref()
            .is_some_and(|value| !uses_only_a_key(value))
        {
            return Ok(false);
        }
        self.set_own_value(SSH_COMMAND, key.map(ssh_command).as_deref())?;
        Ok(true)
    }

    fn own_value(&self, key: &str) -> Result<Option<String>> {
        let output = self
            .cli()
            .output(&self.command_dir(), ["config", "--local", "--get", key])?;
        let value = lossy(&output.stdout).trim().to_owned();
        Ok((output.status.success() && !value.is_empty()).then_some(value))
    }

    fn set_own_value(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(value) => {
                self.write_git(["config", "--local", "--replace-all", "--", key, value])?;
            }
            None if self.has_own_value(key)? => {
                self.write_git(["config", "--local", "--unset-all", "--", key])?;
            }
            None => {}
        }
        Ok(())
    }

    fn has_own_value(&self, key: &str) -> Result<bool> {
        let output = self
            .cli()
            .output(&self.command_dir(), ["config", "--local", "--get-all", key])?;
        Ok(output.status.success())
    }

    pub(crate) fn check_identity(&self) -> Result<()> {
        for variable in ["GIT_COMMITTER_IDENT", "GIT_AUTHOR_IDENT"] {
            self.write_git(["var", variable])?;
        }
        Ok(())
    }

    pub(crate) fn check_identity_for_rebase(&self, onto: &str) -> Result<()> {
        match self.check_identity() {
            Err(Error::IdentityUnknown) if self.is_merged("HEAD", onto).unwrap_or(false) => Ok(()),
            result => result,
        }
    }

    fn global_value(&self, key: &str) -> Result<String> {
        let output = self
            .cli()
            .output(&self.command_dir(), ["config", "--global", "--get", key])?;
        Ok(lossy(&output.stdout).trim().to_owned())
    }
}
