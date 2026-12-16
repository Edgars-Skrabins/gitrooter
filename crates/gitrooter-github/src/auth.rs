use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::device_code::DeviceCodeResponse;
use crate::{Account, DeviceCode, Error, GitHubConfig, Result, SecretToken, TokenStore, http};

const SCOPES: &str = "repo read:user user:email";
const DEVICE_GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";
const SLOW_DOWN_INCREMENT: Duration = Duration::from_secs(5);
const FIRST_RETRY_DELAY: Duration = Duration::from_secs(1);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct OAuthErrorBody {
    error: String,
    error_description: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DeviceCodeReply {
    Code(DeviceCodeResponse),
    Error(OAuthErrorBody),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TokenReply {
    Granted { access_token: SecretToken },
    Error(OAuthErrorBody),
}

enum TokenPoll {
    Granted(SecretToken),
    Pending,
    SlowDown,
}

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
            http: Client::new(),
        }
    }

    pub async fn start_device_flow(&self) -> Result<DeviceCode> {
        if !self.config.is_client_id_configured() {
            return Err(Error::ClientIdNotConfigured);
        }
        let response = http::oauth_post(&self.http, &self.config, "/login/device/code")
            .form(&[
                ("client_id", self.config.client_id.as_str()),
                ("scope", SCOPES),
            ])
            .send()
            .await?;
        let status = response.status();
        let body = response.bytes().await?;
        match serde_json::from_slice(&body) {
            Ok(DeviceCodeReply::Code(code)) => Ok(code.into()),
            Ok(DeviceCodeReply::Error(error)) => Err(oauth_error(status, error)),
            Err(_) => Err(unexpected_response(status)),
        }
    }

    pub async fn poll_for_token(
        &self,
        code: &DeviceCode,
        cancel: CancellationToken,
    ) -> Result<Account> {
        tokio::select! {
            biased;
            () = cancel.cancelled() => Err(Error::Cancelled),
            result = self.poll_until_granted(code) => result,
        }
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

    pub fn token(&self) -> Result<Option<SecretToken>> {
        self.store.load()
    }

    async fn poll_until_granted(&self, code: &DeviceCode) -> Result<Account> {
        let deadline = Instant::now() + code.expires_in;
        let mut interval = code.interval;
        let mut retry_delay = Duration::ZERO;
        loop {
            let wait =
                (interval + retry_delay).min(deadline.saturating_duration_since(Instant::now()));
            tokio::time::sleep(wait).await;
            if Instant::now() >= deadline {
                return Err(Error::Expired);
            }
            match self.request_token(code).await {
                Ok(TokenPoll::Granted(token)) => {
                    let account = self.fetch_account(&token).await?;
                    self.store.save(account.id, &token)?;
                    return Ok(account);
                }
                Ok(TokenPoll::Pending) => retry_delay = Duration::ZERO,
                Ok(TokenPoll::SlowDown) => {
                    interval += SLOW_DOWN_INCREMENT;
                    retry_delay = Duration::ZERO;
                }
                Err(Error::Network(_)) => retry_delay = next_retry_delay(retry_delay),
                Err(error) => return Err(error),
            }
        }
    }

    async fn request_token(&self, code: &DeviceCode) -> Result<TokenPoll> {
        let response = http::oauth_post(&self.http, &self.config, "/login/oauth/access_token")
            .form(&[
                ("client_id", self.config.client_id.as_str()),
                ("device_code", code.device_code.as_str()),
                ("grant_type", DEVICE_GRANT_TYPE),
            ])
            .send()
            .await?;
        let status = response.status();
        let body = response.bytes().await?;
        match serde_json::from_slice(&body) {
            Ok(TokenReply::Granted { access_token }) => Ok(TokenPoll::Granted(access_token)),
            Ok(TokenReply::Error(error)) => match error.error.as_str() {
                "authorization_pending" => Ok(TokenPoll::Pending),
                "slow_down" => Ok(TokenPoll::SlowDown),
                "expired_token" => Err(Error::Expired),
                "access_denied" => Err(Error::AccessDenied),
                _ => Err(oauth_error(status, error)),
            },
            Err(_) => Err(unexpected_response(status)),
        }
    }

    async fn fetch_account(&self, token: &SecretToken) -> Result<Account> {
        let response = http::api_get(&self.http, &self.config, token, "/user")
            .send()
            .await?;
        Ok(http::check_status(response).await?.json().await?)
    }
}

fn next_retry_delay(previous: Duration) -> Duration {
    if previous.is_zero() {
        FIRST_RETRY_DELAY
    } else {
        (previous * 2).min(MAX_RETRY_DELAY)
    }
}

fn oauth_error(status: StatusCode, error: OAuthErrorBody) -> Error {
    Error::Api {
        status: status.as_u16(),
        message: error.error_description.unwrap_or(error.error),
    }
}

fn unexpected_response(status: StatusCode) -> Error {
    Error::Api {
        status: status.as_u16(),
        message: "unexpected response from GitHub".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delay_doubles_up_to_a_limit() {
        let mut delay = Duration::ZERO;
        let mut delays = Vec::new();
        for _ in 0..7 {
            delay = next_retry_delay(delay);
            delays.push(delay.as_secs());
        }
        assert_eq!(delays, vec![1, 2, 4, 8, 16, 30, 30]);
    }
}
