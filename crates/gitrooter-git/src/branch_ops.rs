use crate::ref_names::{BRANCH_PREFIX, check_revision};
use crate::{CommitId, HttpsCredential, Repository, Result};

impl Repository {
    pub fn create_branch(
        &self,
        name: &str,
        start_point: Option<&str>,
        checkout: bool,
    ) -> Result<()> {
        let name = self.check_ref_name(BRANCH_PREFIX, name)?;
        let start_point = start_point.map(check_revision).transpose()?;
        let mut args = if checkout {
            vec!["switch", "-q", "-c", name, "--end-of-options"]
        } else {
            vec!["branch", "--end-of-options", name]
        };
        args.extend(start_point);
        self.write_git(args)?;
        Ok(())
    }

    pub fn checkout_branch(&self, name: &str) -> Result<()> {
        let name = check_revision(name)?;
        self.write_git(["switch", "-q", "--end-of-options", name])?;
        Ok(())
    }

    pub fn checkout_commit(&self, commit: &CommitId) -> Result<()> {
        self.write_git([
            "switch",
            "-q",
            "--detach",
            "--end-of-options",
            commit.as_str(),
        ])?;
        Ok(())
    }

    pub fn rename_branch(&self, name: &str, new_name: &str) -> Result<()> {
        let name = check_revision(name)?;
        let new_name = self.check_ref_name(BRANCH_PREFIX, new_name)?;
        self.write_git(["branch", "-m", "--end-of-options", name, new_name])?;
        Ok(())
    }

    pub fn delete_branch(&self, name: &str, force: bool) -> Result<()> {
        let name = check_revision(name)?;
        self.write_git([
            "branch",
            if force { "-D" } else { "-d" },
            "--end-of-options",
            name,
        ])?;
        Ok(())
    }

    pub fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<()> {
        let branch = check_revision(branch)?;
        let option = match upstream {
            Some(upstream) => format!("--set-upstream-to={}", check_revision(upstream)?),
            None => "--unset-upstream".to_owned(),
        };
        self.write_git(["branch", &option, "--end-of-options", branch])?;
        Ok(())
    }

    pub fn checkout_remote_branch(&self, remote_branch: &str, local_name: &str) -> Result<()> {
        let remote_branch = check_revision(remote_branch)?;
        let local_name = self.check_ref_name(BRANCH_PREFIX, local_name)?;
        self.write_git([
            "switch",
            "-q",
            "-c",
            local_name,
            "--track",
            "--end-of-options",
            remote_branch,
        ])?;
        Ok(())
    }

    pub fn delete_remote_branch(
        &self,
        remote: &str,
        branch: &str,
        credential: Option<&HttpsCredential>,
    ) -> Result<()> {
        let remote = check_revision(remote)?;
        let branch = self.check_ref_name(BRANCH_PREFIX, branch)?;
        let refspec = format!("{BRANCH_PREFIX}{branch}");
        self.transfer(
            &["push", "--delete", "--", remote, &refspec],
            credential,
            &mut |_| {},
        )
    }
}
