use crate::RemoteRepository;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryPage {
    pub page: u32,
    pub repositories: Vec<RemoteRepository>,
    pub next_page: Option<u32>,
    pub last_page: Option<u32>,
}
