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

    pub async fn account(&self, account_id: u64) -> Result<Account> {
        let token = self.token(account_id)?.ok_or(Error::Unauthorized)?;
        self.fetch_account(&token).await
    }

    pub fn sign_out(&self, account_id: u64) -> Result<()> {
        self.store.delete(account_id)
    }

    pub fn former_account(&self) -> Result<Option<u64>> {
        self.store.former_account()
    }

    pub fn client(&self, account_id: u64) -> Result<GitHubClient> {
        let token = self.token(account_id)?.ok_or(Error::Unauthorized)?;
        Ok(GitHubClient::with_http(
            self.config.clone(),
            token,
            self.http.clone(),
        ))
    }

    pub fn releases(&self) -> ReleaseFeed {
        ReleaseFeed::new(self.config.clone(), self.http.clone())
    }

    pub fn token(&self, account_id: u64) -> Result<Option<SecretToken>> {
        self.store.load(account_id)
    }

    async fn fetch_account(&self, token: &SecretToken) -> Result<Account> {
        let response = http::api_get(&self.http, &self.config, token, "/user")
            .send()
            .await?;
        Ok(http::check_status(response).await?.json().await?)
    }
}
