use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::{ACCEPT, HeaderMap, RETRY_AFTER, USER_AGENT};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::Deserialize;

use crate::{Error, GitHubConfig, Result, SecretToken};

const USER_AGENT_VALUE: &str = concat!("gitrooter/", env!("CARGO_PKG_VERSION"));
const API_VERSION: &str = "2022-11-28";
const RATE_LIMIT_REMAINING: &str = "x-ratelimit-remaining";
const RATE_LIMIT_RESET: &str = "x-ratelimit-reset";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Deserialize)]
struct ApiErrorBody {
    message: String,
}

pub(crate) fn client() -> Client {
    Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .unwrap_or_default()
}

pub(crate) fn api_post(
    http: &Client,
    config: &GitHubConfig,
    token: &SecretToken,
    path: &str,
) -> RequestBuilder {
    with_headers(http.post(config.api_url(path)), token)
}

pub(crate) fn api_get(
    http: &Client,
    config: &GitHubConfig,
    token: &SecretToken,
    path: &str,
) -> RequestBuilder {
    with_headers(http.get(config.api_url(path)), token)
}

pub(crate) fn public_get(http: &Client, url: &str) -> RequestBuilder {
    with_public_headers(http.get(url))
}

fn with_headers(request: RequestBuilder, token: &SecretToken) -> RequestBuilder {
    with_public_headers(request).bearer_auth(token.expose())
}

fn with_public_headers(request: RequestBuilder) -> RequestBuilder {
    request
        .header(USER_AGENT, USER_AGENT_VALUE)
        .header(ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
}

pub(crate) async fn check_status(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    if status == StatusCode::UNAUTHORIZED {
        return Err(Error::Unauthorized);
    }
    if is_rate_limited(status, response.headers()) {
        return Err(Error::RateLimited {
            reset_at: rate_limit_reset(response.headers()),
        });
    }
    let body = response.bytes().await?;
    let message = serde_json::from_slice::<ApiErrorBody>(&body)
        .map(|body| body.message)
        .unwrap_or_else(|_| status.canonical_reason().unwrap_or_default().to_string());
    Err(Error::Api {
        status: status.as_u16(),
        message,
    })
}

fn is_rate_limited(status: StatusCode, headers: &HeaderMap) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS
        || (status == StatusCode::FORBIDDEN
            && (header_u64(headers, RATE_LIMIT_REMAINING) == Some(0)
                || headers.contains_key(RETRY_AFTER)))
}

fn rate_limit_reset(headers: &HeaderMap) -> Option<SystemTime> {
    if let Some(seconds) = header_u64(headers, RETRY_AFTER.as_str()) {
        return Some(SystemTime::now() + Duration::from_secs(seconds));
    }
    header_u64(headers, RATE_LIMIT_RESET).map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds))
}

fn header_u64(headers: &HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use reqwest::header::HeaderValue;

    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_static(value));
        }
        headers
    }

    #[test]
    fn forbidden_with_exhausted_quota_is_rate_limited() {
        let headers = headers(&[(RATE_LIMIT_REMAINING, "0")]);
        assert!(is_rate_limited(StatusCode::FORBIDDEN, &headers));
    }

    #[test]
    fn forbidden_with_quota_left_is_not_rate_limited() {
        let headers = headers(&[(RATE_LIMIT_REMAINING, "12")]);
        assert!(!is_rate_limited(StatusCode::FORBIDDEN, &headers));
    }

    #[test]
    fn too_many_requests_is_rate_limited() {
        assert!(is_rate_limited(
            StatusCode::TOO_MANY_REQUESTS,
            &HeaderMap::new()
        ));
    }

    #[test]
    fn reset_comes_from_rate_limit_header() {
        let headers = headers(&[(RATE_LIMIT_RESET, "1700000000")]);
        assert_eq!(
            rate_limit_reset(&headers),
            Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        );
    }

    #[test]
    fn reset_prefers_retry_after() {
        let headers = headers(&[("retry-after", "60"), (RATE_LIMIT_RESET, "1700000000")]);
        let reset_at = rate_limit_reset(&headers).unwrap();
        assert!(reset_at > SystemTime::now() + Duration::from_secs(50));
    }
}
