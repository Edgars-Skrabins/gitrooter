use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use reqwest::header::{ETAG, IF_NONE_MATCH};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::pagination::page_links;
use crate::{GitHubConfig, RemoteRepository, RepositoryPage, Result, SecretToken, graphql, http};

const REPOSITORIES_PATH: &str =
    "/user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100";

struct CachedPage {
    etag: String,
    page: RepositoryPage,
}

pub struct GitHubClient {
    config: GitHubConfig,
    token: SecretToken,
    http: Client,
    pages: Mutex<HashMap<u32, CachedPage>>,
}

impl GitHubClient {
    pub fn new(config: GitHubConfig, token: SecretToken) -> Self {
        Self::with_http(config, token, http::client())
    }

    pub(crate) fn with_http(config: GitHubConfig, token: SecretToken, http: Client) -> Self {
        Self {
            config,
            token,
            http,
            pages: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn get(&self, path: &str) -> RequestBuilder {
        http::api_get(&self.http, &self.config, &self.token, path)
    }

    pub(crate) async fn query_repository<T: DeserializeOwned>(
        &self,
        query: &str,
        variables: Value,
    ) -> Result<T> {
        graphql::query_repository(&self.http, &self.config, &self.token, query, variables).await
    }

    pub async fn list_repositories(&self, page: u32) -> Result<RepositoryPage> {
        let page = page.max(1);
        let path = format!("{REPOSITORIES_PATH}&page={page}");
        let mut request = self.get(&path);
        if let Some(etag) = self.cached_etag(page) {
            request = request.header(IF_NONE_MATCH, etag);
        }
        let mut response = request.send().await?;
        if response.status() == StatusCode::NOT_MODIFIED {
            if let Some(cached) = self.cached_page(page) {
                return Ok(cached);
            }
            response = self.get(&path).send().await?;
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
