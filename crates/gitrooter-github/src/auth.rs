use reqwest::Client;

use crate::{
    Account, Error, GitHubClient, GitHubConfig, ReleaseFeed, Result, SecretToken, TokenStore, http,
};

pub struct GitHubAuth {
    config: GitHubConfig,
    store: Box<dyn TokenStore>,
    http: Client,
}

impl GitHubAuth {
    pub fn new(config: GitHubConfig, store: Box<dyn TokenStore>) -> Self {
        Self {
            config,
            store,
            http: http::client(),
        }
    }

    pub async fn sign_in(&self, token: SecretToken) -> Result<Account> {
        let account = self.fetch_account(&token).await?;
        self.store.save(account.id, &token)?;
        Ok(account)
    }

    pub async fn current_account(&self) -> Result<Option<Account>> {
        let Some(token) = self.store.load()? else {
            return Ok(None);
        };
        match self.fetch_account(&token).await {
            Ok(account) => Ok(Some(account)),
            Err(Error::Unauthorized) => {
                self.store.clear()?;
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }

    pub async fn sign_out(&self) -> Result<()> {
        self.store.clear()
    }

    pub fn client(&self) -> Result<GitHubClient> {
        let token = self.token()?.ok_or(Error::Unauthorized)?;
        Ok(GitHubClient::with_http(
            self.config.clone(),
            token,
            self.http.clone(),
        ))
    }

    pub fn releases(&self) -> ReleaseFeed {
        ReleaseFeed::new(self.config.clone(), self.http.clone())
    }

    pub fn token(&self) -> Result<Option<SecretToken>> {
        self.store.load()
    }

    async fn fetch_account(&self, token: &SecretToken) -> Result<Account> {
        let response = http::api_get(&self.http, &self.config, token, "/user")
            .send()
            .await?;
        Ok(http::check_status(response).await?.json().await?)
    }
}
