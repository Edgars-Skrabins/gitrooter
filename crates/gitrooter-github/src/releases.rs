use std::time::Duration;

use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;

use crate::{GitHubConfig, RepositoryName, Result, http};

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    #[serde(rename = "html_url")]
    pub page: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    pub size: u64,
    pub digest: Option<String>,
}

#[derive(Clone)]
pub struct ReleaseFeed {
    config: GitHubConfig,
    http: Client,
}

pub struct Download {
    response: Response,
}

impl ReleaseFeed {
    pub(crate) fn new(config: GitHubConfig, http: Client) -> Self {
        Self { config, http }
    }

    pub async fn latest(&self, repository: &RepositoryName) -> Result<Option<Release>> {
        let path = format!("/repos/{repository}/releases/latest");
        let response = http::public_get(&self.http, &self.config.api_url(&path))
            .send()
            .await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(http::check_status(response).await?.json().await?))
    }

    pub async fn download(&self, asset: &ReleaseAsset) -> Result<Download> {
        let response = http::public_get(&self.http, &asset.url)
            .timeout(DOWNLOAD_TIMEOUT)
            .send()
            .await?;
        Ok(Download {
            response: http::check_status(response).await?,
        })
    }
}

impl Download {
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>> {
        Ok(self.response.chunk().await?.map(|chunk| chunk.to_vec()))
    }
}
