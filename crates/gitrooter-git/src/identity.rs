use crate::text::lossy;
use crate::{Error, Repository, Result};

const NAME: &str = "user.name";
const EMAIL: &str = "user.email";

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
