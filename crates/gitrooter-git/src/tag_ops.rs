use crate::ref_names::{TAG_PREFIX, check_revision};
use crate::{CommitId, HttpsCredential, Repository, Result};

impl Repository {
    pub fn create_tag(&self, name: &str, commit: &CommitId, message: Option<&str>) -> Result<()> {
        let name = self.check_ref_name(TAG_PREFIX, name)?;
        match message {
            Some(message) => self.write_git_with_input(
                [
                    "tag",
                    "-a",
                    "--cleanup=whitespace",
                    "-F",
                    "-",
                    "--end-of-options",
                    name,
                    commit.as_str(),
                ],
                Some(message.as_bytes()),
            )?,
            None => self.write_git(["tag", "--end-of-options", name, commit.as_str()])?,
        };
        Ok(())
    }

    pub fn delete_tag(&self, name: &str) -> Result<()> {
        let name = check_revision(name)?;
        self.write_git(["tag", "-d", "--end-of-options", name])?;
        Ok(())
    }

    pub fn push_tag(
        &self,
        remote: &str,
        name: &str,
        credential: Option<&HttpsCredential>,
    ) -> Result<()> {
        let remote = check_revision(remote)?;
        let name = self.check_ref_name(TAG_PREFIX, name)?;
        let refspec = format!("{TAG_PREFIX}{name}:{TAG_PREFIX}{name}");
        self.transfer(&["push", "--", remote, &refspec], credential, &mut |_| {})
    }

    pub fn delete_remote_tag(
        &self,
        remote: &str,
        name: &str,
        credential: Option<&HttpsCredential>,
    ) -> Result<()> {
        let remote = check_revision(remote)?;
        let name = self.check_ref_name(TAG_PREFIX, name)?;
        let refspec = format!("{TAG_PREFIX}{name}");
        self.transfer(
            &["push", "--delete", "--", remote, &refspec],
            credential,
            &mut |_| {},
        )
    }
}
