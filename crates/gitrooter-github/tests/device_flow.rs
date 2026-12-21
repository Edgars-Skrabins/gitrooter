mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use gitrooter_github::{
    CLIENT_ID_PLACEHOLDER, Error, GitHubAuth, GitHubConfig, SecretToken, TokenStore,
};
use serde_json::json;
use support::MemoryTokenStore;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CLIENT_ID: &str = "test-client";
const TOKEN: &str = "gho_test_token";

fn config(server: &MockServer) -> GitHubConfig {
    GitHubConfig {
        api_base: server.uri(),
        oauth_base: server.uri(),
        client_id: CLIENT_ID.to_string(),
    }
}

fn auth(server: &MockServer) -> GitHubAuth {
    GitHubAuth::new(config(server), Box::new(MemoryTokenStore::new()))
}

fn signed_in_auth(server: &MockServer) -> GitHubAuth {
    let store = MemoryTokenStore::new();
    store
        .save(583231, &SecretToken::new(TOKEN.to_string()))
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

async fn mount_device_code(server: &MockServer, expires_in: u64, interval: u64) {
    Mock::given(method("POST"))
        .and(path("/login/device/code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": "device-123",
            "user_code": "WDJB-MJHT",
            "verification_uri": "https://github.com/login/device",
            "expires_in": expires_in,
            "interval": interval
        })))
        .mount(server)
        .await;
}

async fn mount_token_reply(
    server: &MockServer,
    body: serde_json::Value,
    times: Option<u64>,
    priority: u8,
) {
    let mock = Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .with_priority(priority);
    let mock = match times {
        Some(times) => mock.up_to_n_times(times),
        None => mock,
    };
    mock.mount(server).await;
}

async fn mount_token_error(server: &MockServer, error: &str, times: Option<u64>) {
    mount_token_reply(server, json!({ "error": error }), times, 1).await;
}

async fn mount_token_success(server: &MockServer) {
    mount_token_reply(
        server,
        json!({
            "access_token": TOKEN,
            "token_type": "bearer",
            "scope": "repo,read:user,user:email"
        }),
        None,
        2,
    )
    .await;
}

async fn mount_user(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/user"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(user_body()))
        .mount(server)
        .await;
}

async fn token_requests(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/login/oauth/access_token")
        .count()
}

#[tokio::test]
async fn start_device_flow_requests_code_with_client_id_and_scopes() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/login/device/code"))
        .and(header("accept", "application/json"))
        .and(body_string_contains("client_id=test-client"))
        .and(body_string_contains("scope=repo+read%3Auser+user%3Aemail"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": "device-123",
            "user_code": "WDJB-MJHT",
            "verification_uri": "https://github.com/login/device",
            "expires_in": 900,
            "interval": 5
        })))
        .expect(1)
        .mount(&server)
        .await;

    let code = auth(&server).start_device_flow().await.unwrap();

    assert_eq!(code.user_code, "WDJB-MJHT");
    assert_eq!(code.verification_uri, "https://github.com/login/device");
    assert_eq!(code.expires_in, Duration::from_secs(900));
    assert_eq!(code.interval, Duration::from_secs(5));
    assert!(!format!("{code:?}").contains("device-123"));
}

#[tokio::test]
async fn start_device_flow_without_client_id_fails_without_request() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let config = GitHubConfig {
        client_id: CLIENT_ID_PLACEHOLDER.to_string(),
        ..config(&server)
    };
    let auth = GitHubAuth::new(config, Box::new(MemoryTokenStore::new()));

    let result = auth.start_device_flow().await;

    assert!(matches!(result, Err(Error::ClientIdNotConfigured)));
}

#[tokio::test]
async fn start_device_flow_reports_oauth_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/login/device/code"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": "device_flow_disabled",
            "error_description": "Device flow is disabled for this app."
        })))
        .mount(&server)
        .await;

    let result = auth(&server).start_device_flow().await;

    match result {
        Err(Error::Api { status, message }) => {
            assert_eq!(status, 400);
            assert_eq!(message, "Device flow is disabled for this app.");
        }
        other => panic!("unexpected result: {:?}", other.map(|_| ())),
    }
}

#[tokio::test]
async fn poll_waits_through_pending_then_stores_token_and_account() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 0).await;
    mount_token_error(&server, "authorization_pending", Some(2)).await;
    mount_token_success(&server).await;
    mount_user(&server).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();

    let account = auth
        .poll_for_token(&code, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(account.id, 583231);
    assert_eq!(account.login, "octocat");
    assert_eq!(account.display_name.as_deref(), Some("The Octocat"));
    assert_eq!(
        account.avatar_url,
        "https://avatars.githubusercontent.com/u/583231"
    );
    assert_eq!(token_requests(&server).await, 3);
    assert_eq!(auth.token().unwrap().unwrap().expose(), TOKEN);
}

#[tokio::test]
async fn poll_sends_device_code_and_grant_type() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 0).await;
    Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .and(body_string_contains("client_id=test-client"))
        .and(body_string_contains("device_code=device-123"))
        .and(body_string_contains(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code",
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "access_token": TOKEN })))
        .expect(1)
        .mount(&server)
        .await;
    mount_user(&server).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();

    let account = auth.poll_for_token(&code, CancellationToken::new()).await;

    assert!(account.is_ok());
}

#[tokio::test]
async fn poll_increases_interval_on_slow_down() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 0).await;
    mount_token_error(&server, "slow_down", Some(1)).await;
    mount_token_success(&server).await;
    mount_user(&server).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();
    let started = Instant::now();

    auth.poll_for_token(&code, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(token_requests(&server).await, 2);
    assert!(started.elapsed() >= Duration::from_secs(5));
}

#[tokio::test]
async fn poll_stops_on_expired_token() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 0).await;
    mount_token_error(&server, "expired_token", None).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();

    let result = auth.poll_for_token(&code, CancellationToken::new()).await;

    assert!(matches!(result, Err(Error::Expired)));
    assert_eq!(token_requests(&server).await, 1);
    assert!(auth.token().unwrap().is_none());
}

#[tokio::test]
async fn poll_stops_when_code_lifetime_elapses() {
    let server = MockServer::start().await;
    mount_device_code(&server, 1, 2).await;
    mount_token_error(&server, "authorization_pending", None).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();

    let result = auth.poll_for_token(&code, CancellationToken::new()).await;

    assert!(matches!(result, Err(Error::Expired)));
    assert_eq!(token_requests(&server).await, 0);
    assert!(auth.token().unwrap().is_none());
}

#[tokio::test]
async fn poll_stops_on_access_denied() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 0).await;
    mount_token_error(&server, "authorization_pending", Some(1)).await;
    mount_token_reply(&server, json!({ "error": "access_denied" }), None, 2).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();

    let result = auth.poll_for_token(&code, CancellationToken::new()).await;

    assert!(matches!(result, Err(Error::AccessDenied)));
    assert_eq!(token_requests(&server).await, 2);
    assert!(auth.token().unwrap().is_none());
}

#[tokio::test]
async fn poll_reports_unknown_oauth_error() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 0).await;
    mount_token_reply(
        &server,
        json!({ "error": "incorrect_device_code", "error_description": "The device code is invalid." }),
        None,
        1,
    )
    .await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();

    let result = auth.poll_for_token(&code, CancellationToken::new()).await;

    match result {
        Err(Error::Api { message, .. }) => assert_eq!(message, "The device code is invalid."),
        other => panic!("unexpected result: {:?}", other.map(|_| ())),
    }
}

#[tokio::test]
async fn poll_honours_cancellation_while_pending() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 1).await;
    mount_token_error(&server, "authorization_pending", None).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        trigger.cancel();
    });

    let result = auth.poll_for_token(&code, cancel).await;

    assert!(matches!(result, Err(Error::Cancelled)));
    let requests = token_requests(&server).await;
    assert!(requests >= 1);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(token_requests(&server).await, requests);
    assert!(auth.token().unwrap().is_none());
}

#[tokio::test]
async fn poll_returns_immediately_when_already_cancelled() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 5).await;
    mount_token_success(&server).await;
    let auth = auth(&server);
    let code = auth.start_device_flow().await.unwrap();
    let cancel = CancellationToken::new();
    cancel.cancel();

    let result = auth.poll_for_token(&code, cancel).await;

    assert!(matches!(result, Err(Error::Cancelled)));
    assert_eq!(token_requests(&server).await, 0);
}

#[tokio::test]
async fn current_account_returns_account_for_valid_token() {
    let server = MockServer::start().await;
    mount_user(&server).await;
    let auth = signed_in_auth(&server);

    let account = auth.current_account().await.unwrap().unwrap();

    assert_eq!(account.login, "octocat");
    assert_eq!(auth.token().unwrap().unwrap().expose(), TOKEN);
}

#[tokio::test]
async fn current_account_clears_token_on_unauthorized() {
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

    let account = auth.current_account().await.unwrap();

    assert!(account.is_none());
    assert!(auth.token().unwrap().is_none());
}

#[tokio::test]
async fn current_account_without_token_makes_no_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(user_body()))
        .expect(0)
        .mount(&server)
        .await;

    let account = auth(&server).current_account().await.unwrap();

    assert!(account.is_none());
}

#[tokio::test]
async fn current_account_reports_rate_limit_and_keeps_token() {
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

    let result = auth.current_account().await;

    match result {
        Err(Error::RateLimited { reset_at }) => assert_eq!(
            reset_at,
            Some(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        ),
        other => panic!("unexpected result: {other:?}"),
    }
    assert!(auth.token().unwrap().is_some());
}

#[tokio::test]
async fn current_account_reports_api_error_and_keeps_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(
            ResponseTemplate::new(500).set_body_json(json!({ "message": "Server Error" })),
        )
        .mount(&server)
        .await;
    let auth = signed_in_auth(&server);

    let result = auth.current_account().await;

    match result {
        Err(Error::Api { status, message }) => {
            assert_eq!(status, 500);
            assert_eq!(message, "Server Error");
        }
        other => panic!("unexpected result: {other:?}"),
    }
    assert!(auth.token().unwrap().is_some());
}

#[tokio::test]
async fn sign_out_clears_stored_token() {
    let server = MockServer::start().await;
    let auth = signed_in_auth(&server);

    auth.sign_out().await.unwrap();

    assert!(auth.token().unwrap().is_none());
    assert!(auth.current_account().await.unwrap().is_none());
}

async fn flaky_proxy(server: &MockServer, dropped: usize) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let uri = format!("http://{}", listener.local_addr().unwrap());
    let target = server.address().to_owned();
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&accepted);
    tokio::spawn(async move {
        while let Ok((mut inbound, _)) = listener.accept().await {
            if counter.fetch_add(1, Ordering::SeqCst) < dropped {
                drop(inbound);
                continue;
            }
            tokio::spawn(async move {
                if let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await {
                    tokio::io::copy_bidirectional(&mut inbound, &mut outbound)
                        .await
                        .ok();
                }
            });
        }
    });
    (uri, accepted)
}

#[tokio::test]
async fn poll_retries_after_transient_network_errors() {
    let server = MockServer::start().await;
    mount_device_code(&server, 900, 0).await;
    mount_token_success(&server).await;
    mount_user(&server).await;
    let code = auth(&server).start_device_flow().await.unwrap();
    let (proxy, accepted) = flaky_proxy(&server, 2).await;
    let config = GitHubConfig {
        oauth_base: proxy,
        ..config(&server)
    };
    let auth = GitHubAuth::new(config, Box::new(MemoryTokenStore::new()));

    let account = auth
        .poll_for_token(&code, CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(account.login, "octocat");
    assert!(accepted.load(Ordering::SeqCst) >= 3);
    assert_eq!(token_requests(&server).await, 1);
    assert_eq!(auth.token().unwrap().unwrap().expose(), TOKEN);
}

#[tokio::test]
async fn poll_gives_up_on_network_errors_when_the_code_expires() {
    let server = MockServer::start().await;
    mount_device_code(&server, 2, 0).await;
    let code = auth(&server).start_device_flow().await.unwrap();
    let (proxy, accepted) = flaky_proxy(&server, usize::MAX).await;
    let config = GitHubConfig {
        oauth_base: proxy,
        ..config(&server)
    };
    let auth = GitHubAuth::new(config, Box::new(MemoryTokenStore::new()));

    let result = auth.poll_for_token(&code, CancellationToken::new()).await;

    assert!(matches!(result, Err(Error::Expired)), "{result:?}");
    assert!(accepted.load(Ordering::SeqCst) >= 1);
}
