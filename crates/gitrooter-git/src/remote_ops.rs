use crate::{Repository, Result};

impl Repository {
    pub fn add_remote(&self, name: &str, url: &str) -> Result<()> {
        self.write_git(["remote", "add", "--", name, url])?;
        Ok(())
    }

    pub fn rename_remote(&self, name: &str, new_name: &str) -> Result<()> {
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
}
