use reqwest::Client;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{Error, GitHubConfig, Result, SecretToken, http};

const RATE_LIMITED: &str = "RATE_LIMITED";

#[derive(Deserialize)]
struct Answer<T> {
    data: Option<RepositoryAnswer<T>>,
    #[serde(default)]
    errors: Vec<QueryError>,
}

#[derive(Deserialize)]
struct RepositoryAnswer<T> {
    repository: Option<T>,
}

#[derive(Deserialize)]
struct QueryError {
    #[serde(rename = "type", default)]
    kind: String,
    message: String,
}

pub(crate) async fn query_repository<T: DeserializeOwned>(
    http: &Client,
    config: &GitHubConfig,
    token: &SecretToken,
    query: &str,
    variables: Value,
) -> Result<T> {
    let body = json!({ "query": query, "variables": variables });
    let response = http::api_post(http, config, token, "/graphql")
        .json(&body)
        .send()
        .await?;
    let answer: Answer<T> = http::check_status(response).await?.json().await?;
    if let Some(repository) = answer.data.and_then(|data| data.repository) {
        return Ok(repository);
    }
    Err(query_failure(answer.errors))
}

fn query_failure(errors: Vec<QueryError>) -> Error {
    if errors.iter().any(|error| error.kind == RATE_LIMITED) {
        return Error::RateLimited { reset_at: None };
    }
    let message = errors.into_iter().next().map_or_else(
        || "it sent an empty answer".to_owned(),
        |error| error.message,
    );
    Error::Query { message }
}
