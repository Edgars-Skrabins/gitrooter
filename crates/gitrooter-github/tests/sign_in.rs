mod support;

use std::time::Duration;

use gitrooter_github::{Error, GitHubAuth, GitHubConfig, SecretToken, TokenStore};
use serde_json::json;
use support::MemoryTokenStore;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ID: u64 = 583231;
const TOKEN: &str = "ghp_test_token";

fn config(server: &MockServer) -> GitHubConfig {
    GitHubConfig {
        api_base: server.uri(),
    }
}

fn auth(server: &MockServer) -> GitHubAuth {
    GitHubAuth::new(config(server), Box::new(MemoryTokenStore::new()))
}

fn signed_in_auth(server: &MockServer) -> GitHubAuth {
    let store = MemoryTokenStore::new();
    store
        .save(ID, &SecretToken::new(TOKEN.to_string()))
        .unwrap();
    GitHubAuth::new(config(server), Box::new(store))
}

fn user_body() -> serde_json::Value {
    json!({
        "id": 583231,
        "login": "octocat",
        "name": "The Octocat",
        "avatar_url": "https://avatars.githubusercontent.com/u/583231"
    })
}

async fn mount_user(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/user"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(user_body()))
        .mount(server)
        .await;
}

#[tokio::test]
async fn sign_in_checks_and_stores_the_token() {
    let server = MockServer::start().await;
    mount_user(&server).await;
    let auth = auth(&server);

    let account = auth
        .sign_in(SecretToken::new(TOKEN.to_string()))
        .await
        .unwrap();

    assert_eq!(account.login, "octocat");
    assert_eq!(auth.token(ID).unwrap().unwrap().expose(), TOKEN);
}

#[tokio::test]
async fn a_refused_token_does_not_replace_the_stored_one() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let auth = signed_in_auth(&server);

    let result = auth
        .sign_in(SecretToken::new("ghp_wrong".to_string()))
        .await;

    assert!(matches!(result, Err(Error::Unauthorized)));
    assert_eq!(auth.token(ID).unwrap().unwrap().expose(), TOKEN);
}

#[tokio::test]
async fn accounts_are_read_with_their_token() {
    let server = MockServer::start().await;
    mount_user(&server).await;
    let auth = signed_in_auth(&server);

    let account = auth.account(ID).await.unwrap();

    assert_eq!(account.login, "octocat");
    assert_eq!(auth.token(ID).unwrap().unwrap().expose(), TOKEN);
}

#[tokio::test]
async fn a_refused_account_keeps_its_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(
            ResponseTemplate::new(401).set_body_json(json!({ "message": "Bad credentials" })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let auth = signed_in_auth(&server);

    assert!(matches!(auth.account(ID).await, Err(Error::Unauthorized)));
    assert!(auth.token(ID).unwrap().is_some());
}

#[tokio::test]
async fn account_without_token_makes_no_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(user_body()))
        .expect(0)
        .mount(&server)
        .await;

    let account = auth(&server).account(ID).await;

    assert!(matches!(account, Err(Error::Unauthorized)));
}

#[tokio::test]
async fn account_reports_rate_limit_and_keeps_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", "1700000000")
                .set_body_json(json!({ "message": "API rate limit exceeded" })),
        )
        .mount(&server)
        .await;
    let auth = signed_in_auth(&server);

    let result = auth.account(ID).await;

    match result {
        Err(Error::RateLimited { reset_at }) => assert_eq!(
            reset_at,
            Some(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        ),
        other => panic!("unexpected result: {other:?}"),
    }
    assert!(auth.token(ID).unwrap().is_some());
}

#[tokio::test]
async fn account_reports_api_error_and_keeps_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(
            ResponseTemplate::new(500).set_body_json(json!({ "message": "Server Error" })),
        )
        .mount(&server)
        .await;
    let auth = signed_in_auth(&server);

    let result = auth.account(ID).await;

    match result {
        Err(Error::Api { status, message }) => {
            assert_eq!(status, 500);
            assert_eq!(message, "Server Error");
        }
        other => panic!("unexpected result: {other:?}"),
    }
    assert!(auth.token(ID).unwrap().is_some());
}

#[tokio::test]
async fn signing_out_removes_only_that_token() {
    let server = MockServer::start().await;
    let auth = signed_in_auth(&server);

    auth.sign_out(ID + 1).unwrap();
    assert!(auth.token(ID).unwrap().is_some());

    auth.sign_out(ID).unwrap();
    assert!(auth.token(ID).unwrap().is_none());
}
