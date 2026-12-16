use crate::{CommitId, HttpsCredential, Repository, Result};

impl Repository {
    pub fn create_branch(
        &self,
        name: &str,
        start_point: Option<&str>,
        checkout: bool,
    ) -> Result<()> {
        let mut args = if checkout {
            vec!["switch", "-q", "-c", name]
        } else {
            vec!["branch", name]
        };
        args.extend(start_point);
        self.write_git(args)?;
        Ok(())
    }

    pub fn checkout_branch(&self, name: &str) -> Result<()> {
        self.write_git(["switch", "-q", name])?;
        Ok(())
    }

    pub fn checkout_commit(&self, commit: &CommitId) -> Result<()> {
        self.write_git(["switch", "-q", "--detach", commit.as_str()])?;
        Ok(())
    }

    pub fn rename_branch(&self, name: &str, new_name: &str) -> Result<()> {
        self.write_git(["branch", "-m", name, new_name])?;
        Ok(())
    }

    pub fn delete_branch(&self, name: &str, force: bool) -> Result<()> {
        self.write_git(["branch", if force { "-D" } else { "-d" }, name])?;
        Ok(())
    }

    pub fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<()> {
        let option = match upstream {
            Some(upstream) => format!("--set-upstream-to={upstream}"),
            None => "--unset-upstream".to_owned(),
        };
        self.write_git(["branch", &option, branch])?;
        Ok(())
    }

    pub fn checkout_remote_branch(&self, remote_branch: &str, local_name: &str) -> Result<()> {
        self.write_git(["switch", "-q", "-c", local_name, "--track", remote_branch])?;
        Ok(())
    }

    pub fn delete_remote_branch(
        &self,
        remote: &str,
        branch: &str,
        credential: Option<&HttpsCredential>,
    ) -> Result<()> {
        let refspec = format!("refs/heads/{branch}");
        self.transfer(
            &["push", remote, "--delete", &refspec],
            credential,
            &mut |_| {},
        )
    }
}
