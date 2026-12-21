use crate::text::lossy;
use crate::{Repository, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub fetch_url: Option<String>,
    pub push_url: Option<String>,
    pub has_own_push_url: bool,
}

impl Repository {
    pub fn remotes(&self) -> Result<Vec<Remote>> {
        let repo = self.fresh_gix()?;
        let config = repo.config_snapshot();
        let mut remotes = Vec::new();
        for name in repo.remote_names() {
            let remote = repo.find_remote(name.as_slice())?;
            let url = |direction| {
                remote
                    .url(direction)
                    .map(|url| lossy(url.to_bstring().as_ref()))
            };
            remotes.push(Remote {
                name: lossy(name.as_slice()),
                fetch_url: url(gix::remote::Direction::Fetch),
                push_url: url(gix::remote::Direction::Push),
                has_own_push_url: config
                    .plumbing()
                    .string_by("remote", Some(name.as_slice().into()), "pushurl")
                    .is_some(),
            });
        }
        Ok(remotes)
    }
}
