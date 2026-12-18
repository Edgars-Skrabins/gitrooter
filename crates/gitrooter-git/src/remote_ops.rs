use crate::ref_names::REMOTE_PREFIX;
use crate::{Error, Repository, Result};

const REMOTE_PROBE: &str = "/HEAD";
const MISSING_KEY: i32 = 5;

impl Repository {
    pub fn add_remote(&self, name: &str, url: &str) -> Result<()> {
        let name = self.check_remote_name(name)?;
        self.write_git(["remote", "add", "--", name, url])?;
        Ok(())
    }

    pub fn rename_remote(&self, name: &str, new_name: &str) -> Result<()> {
        let new_name = self.check_remote_name(new_name)?;
        self.write_git(["remote", "rename", "--", name, new_name])?;
        Ok(())
    }

    pub fn remove_remote(&self, name: &str) -> Result<()> {
        self.write_git(["remote", "remove", "--", name])?;
        Ok(())
    }

    pub fn set_remote_url(&self, name: &str, url: &str) -> Result<()> {
        self.write_git(["remote", "set-url", "--", name, url])?;
        Ok(())
    }

    pub fn set_remote_push_url(&self, name: &str, url: Option<&str>) -> Result<()> {
        match url {
            Some(url) => {
                self.write_git(["remote", "set-url", "--push", "--", name, url])?;
            }
            None => {
                let key = format!("remote.{name}.pushurl");
                match self.write_git(["config", "--unset-all", &key]) {
                    Err(Error::GitFailed {
                        code: Some(MISSING_KEY),
                        ..
                    }) => {}
                    result => {
                        result?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn check_remote_name<'a>(&self, name: &'a str) -> Result<&'a str> {
        let probe = format!("{name}{REMOTE_PROBE}");
        self.check_ref_name(REMOTE_PREFIX, &probe)
            .map(|_| name)
            .map_err(|_| Error::InvalidRefName {
                name: name.to_owned(),
            })
    }
}
