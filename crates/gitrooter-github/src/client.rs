use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use reqwest::header::{ETAG, IF_NONE_MATCH};
use reqwest::{Client, StatusCode};
use serde::Deserialize;

use crate::pagination::page_links;
use crate::{GitHubConfig, RemoteRepository, RepositoryPage, Result, SecretToken, http};

const REPOSITORIES_PATH: &str =
    "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100";
const SEARCH_PATH: &str = "/search/repositories";
const SEARCH_PAGE_SIZE: &str = "100";

struct CachedPage {
    etag: String,
    page: RepositoryPage,
}

#[derive(Deserialize)]
struct SearchResponse {
    items: Vec<RemoteRepository>,
}

pub struct GitHubClient {
    config: GitHubConfig,
    token: SecretToken,
    http: Client,
    pages: Mutex<HashMap<u32, CachedPage>>,
}

impl GitHubClient {
    pub fn new(config: GitHubConfig, token: SecretToken) -> Self {
        Self {
            config,
            token,
            http: Client::new(),
            pages: Mutex::new(HashMap::new()),
        }
    }

    pub async fn list_repositories(&self, page: u32) -> Result<RepositoryPage> {
        let page = page.max(1);
        let path = format!("{REPOSITORIES_PATH}&page={page}");
        let mut request = http::api_get(&self.http, &self.config, &self.token, &path);
        if let Some(etag) = self.cached_etag(page) {
            request = request.header(IF_NONE_MATCH, etag);
        }
        let mut response = request.send().await?;
        if response.status() == StatusCode::NOT_MODIFIED {
            if let Some(cached) = self.cached_page(page) {
                return Ok(cached);
            }
            response = http::api_get(&self.http, &self.config, &self.token, &path)
                .send()
                .await?;
        }
        let response = http::check_status(response).await?;
        let etag = response
            .headers()
            .get(ETAG)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let links = page_links(response.headers());
        let repositories: Vec<RemoteRepository> = response.json().await?;
        let result = RepositoryPage {
            page,
            repositories,
            next_page: links.next,
            last_page: links.last,
        };
        self.store_page(etag, &result);
        Ok(result)
    }

    pub async fn list_all_repositories(&self) -> Result<Vec<RemoteRepository>> {
        let mut repositories = Vec::new();
        let mut page = Some(1);
        while let Some(number) = page {
            let result = self.list_repositories(number).await?;
            repositories.extend(result.repositories);
            page = result.next_page.filter(|next| *next > number);
        }
        Ok(repositories)
    }

    pub async fn search_repositories(&self, query: &str) -> Result<Vec<RemoteRepository>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let response = http::api_get(&self.http, &self.config, &self.token, SEARCH_PATH)
            .query(&[("q", query), ("per_page", SEARCH_PAGE_SIZE)])
            .send()
            .await?;
        let body: SearchResponse = http::check_status(response).await?.json().await?;
        Ok(body.items)
    }

    fn cached_etag(&self, page: u32) -> Option<String> {
        self.pages().get(&page).map(|cached| cached.etag.clone())
    }

    fn cached_page(&self, page: u32) -> Option<RepositoryPage> {
        self.pages().get(&page).map(|cached| cached.page.clone())
    }

    fn store_page(&self, etag: Option<String>, page: &RepositoryPage) {
        let mut pages = self.pages();
        match etag {
            Some(etag) => {
                pages.insert(
                    page.page,
                    CachedPage {
                        etag,
                        page: page.clone(),
                    },
                );
            }
            None => {
                pages.remove(&page.page);
            }
        }
    }

    fn pages(&self) -> MutexGuard<'_, HashMap<u32, CachedPage>> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
