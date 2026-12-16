use crate::{CommitId, HttpsCredential, Repository, Result};

impl Repository {
    pub fn create_tag(&self, name: &str, commit: &CommitId, message: Option<&str>) -> Result<()> {
        match message {
            Some(message) => self.write_git_with_input(
                [
                    "tag",
                    "-a",
                    "--cleanup=whitespace",
                    "-F",
                    "-",
                    name,
                    commit.as_str(),
                ],
                Some(message.as_bytes()),
            )?,
            None => self.write_git(["tag", name, commit.as_str()])?,
        };
        Ok(())
    }

    pub fn delete_tag(&self, name: &str) -> Result<()> {
        self.write_git(["tag", "-d", name])?;
        Ok(())
    }

    pub fn push_tag(
        &self,
        remote: &str,
        name: &str,
        credential: Option<&HttpsCredential>,
    ) -> Result<()> {
        let refspec = format!("refs/tags/{name}:refs/tags/{name}");
        self.transfer(&["push", "--", remote, &refspec], credential, &mut |_| {})
    }

    pub fn delete_remote_tag(
        &self,
        remote: &str,
        name: &str,
        credential: Option<&HttpsCredential>,
    ) -> Result<()> {
        let refspec = format!("refs/tags/{name}");
        self.transfer(
            &["push", remote, "--delete", &refspec],
            credential,
            &mut |_| {},
        )
    }
}
