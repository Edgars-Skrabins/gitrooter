use std::time::{Duration, UNIX_EPOCH};

use gitrooter_github::{Error, GitHubClient, GitHubConfig, SecretToken};
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "gho_test_token";

fn client(server: &MockServer) -> GitHubClient {
    let config = GitHubConfig {
        api_base: server.uri(),
        oauth_base: server.uri(),
        client_id: "test-client".to_string(),
    };
    GitHubClient::new(config, SecretToken::new(TOKEN.to_string()))
}

fn repository(owner: &str, name: &str) -> serde_json::Value {
    json!({
        "full_name": format!("{owner}/{name}"),
        "owner": { "login": owner },
        "name": name,
        "description": null,
        "private": false,
        "fork": false,
        "default_branch": "main",
        "clone_url": format!("https://github.com/{owner}/{name}.git"),
        "ssh_url": format!("git@github.com:{owner}/{name}.git"),
        "pushed_at": "2026-01-02T03:04:05Z",
        "language": "Rust",
        "stargazers_count": 3
    })
}

fn page_link(server: &MockServer, page: u32) -> String {
    format!(
        "{}/user/repos?affiliation=owner%2Ccollaborator%2Corganization_member&sort=pushed&per_page=100&page={page}",
        server.uri()
    )
}

fn names(repositories: &[gitrooter_github::RemoteRepository]) -> Vec<&str> {
    repositories
        .iter()
        .map(|repository| repository.full_name.as_str())
        .collect()
}

async fn requests_to(server: &MockServer, path: &str) -> Vec<wiremock::Request> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|request| request.url.path() == path)
        .collect()
}

#[tokio::test]
async fn list_requests_owned_collaborator_and_organization_repositories() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(query_param(
            "affiliation",
            "owner,collaborator,organization_member",
        ))
        .and(query_param("sort", "pushed"))
        .and(query_param("per_page", "100"))
        .and(query_param("page", "1"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .and(header("accept", "application/vnd.github+json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            repository("octocat", "hello"),
            repository("octo-org", "shared")
        ])))
        .expect(1)
        .mount(&server)
        .await;

    let page = client(&server).list_repositories(1).await.unwrap();

    assert_eq!(page.page, 1);
    assert_eq!(
        names(&page.repositories),
        ["octocat/hello", "octo-org/shared"]
    );
    assert_eq!(page.next_page, None);
    assert_eq!(page.last_page, None);
    let first = &page.repositories[0];
    assert_eq!(first.owner_login, "octocat");
    assert_eq!(first.https_url, "https://github.com/octocat/hello.git");
    assert_eq!(first.ssh_url, "git@github.com:octocat/hello.git");
    assert_eq!(first.language.as_deref(), Some("Rust"));
    assert_eq!(first.stargazers, 3);
}

#[tokio::test]
async fn list_reports_next_and_last_pages_from_link_header() {
    let server = MockServer::start().await;
    let link = format!(
        r#"<{}>; rel="next", <{}>; rel="last""#,
        page_link(&server, 3),
        page_link(&server, 4)
    );
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(query_param("page", "2"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("link", link.as_str())
                .set_body_json(json!([repository("octocat", "two")])),
        )
        .mount(&server)
        .await;

    let page = client(&server).list_repositories(2).await.unwrap();

    assert_eq!(page.page, 2);
    assert_eq!(page.next_page, Some(3));
    assert_eq!(page.last_page, Some(4));
}

#[tokio::test]
async fn list_all_follows_link_headers_until_the_last_page() {
    let server = MockServer::start().await;
    for (page, next, body) in [
        (1, Some(2), json!([repository("octocat", "one")])),
        (2, Some(3), json!([repository("octo-org", "two")])),
        (3, None, json!([repository("other-org", "three")])),
    ] {
        let mut response = ResponseTemplate::new(200).set_body_json(body);
        if let Some(next) = next {
            let link = format!(
                r#"<{}>; rel="next", <{}>; rel="last""#,
                page_link(&server, next),
                page_link(&server, 3)
            );
            response = response.insert_header("link", link.as_str());
        }
        Mock::given(method("GET"))
            .and(path("/user/repos"))
            .and(query_param("page", page.to_string().as_str()))
            .respond_with(response)
            .expect(1)
            .mount(&server)
            .await;
    }

    let repositories = client(&server).list_all_repositories().await.unwrap();

    assert_eq!(
        names(&repositories),
        ["octocat/one", "octo-org/two", "other-org/three"]
    );
}

#[tokio::test]
async fn list_reuses_cached_page_when_etag_matches() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(header("if-none-match", "\"abc\""))
        .respond_with(ResponseTemplate::new(304))
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"abc\"")
                .set_body_json(json!([repository("octocat", "cached")])),
        )
        .with_priority(2)
        .expect(1)
        .mount(&server)
        .await;
    let client = client(&server);

    let first = client.list_repositories(1).await.unwrap();
    let second = client.list_repositories(1).await.unwrap();

    assert_eq!(first, second);
    assert_eq!(names(&second.repositories), ["octocat/cached"]);
    let requests = requests_to(&server, "/user/repos").await;
    assert_eq!(requests.len(), 2);
    assert!(!requests[0].headers.contains_key("if-none-match"));
}

#[tokio::test]
async fn list_caches_etags_per_page() {
    let server = MockServer::start().await;
    for page in ["1", "2"] {
        Mock::given(method("GET"))
            .and(path("/user/repos"))
            .and(query_param("page", page))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("etag", format!("\"page-{page}\"").as_str())
                    .set_body_json(json!([repository("octocat", page)])),
            )
            .mount(&server)
            .await;
    }
    let client = client(&server);

    client.list_repositories(1).await.unwrap();
    client.list_repositories(2).await.unwrap();
    client.list_repositories(2).await.unwrap();

    let requests = requests_to(&server, "/user/repos").await;
    let sent: Vec<Option<&str>> = requests
        .iter()
        .map(|request| {
            request
                .headers
                .get("if-none-match")
                .and_then(|value| value.to_str().ok())
        })
        .collect();
    assert_eq!(sent, [None, None, Some("\"page-2\"")]);
}

#[tokio::test]
async fn list_replaces_cache_when_content_changes() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"old\"")
                .set_body_json(json!([repository("octocat", "old")])),
        )
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"new\"")
                .set_body_json(json!([repository("octocat", "new")])),
        )
        .with_priority(2)
        .mount(&server)
        .await;
    let client = client(&server);

    client.list_repositories(1).await.unwrap();
    let changed = client.list_repositories(1).await.unwrap();
    let again = client.list_repositories(1).await.unwrap();

    assert_eq!(names(&changed.repositories), ["octocat/new"]);
    assert_eq!(again, changed);
    let requests = requests_to(&server, "/user/repos").await;
    assert_eq!(
        requests[2]
            .headers
            .get("if-none-match")
            .and_then(|value| value.to_str().ok()),
        Some("\"new\"")
    );
}

#[tokio::test]
async fn list_reports_rate_limit() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", "1700000000")
                .set_body_json(json!({ "message": "API rate limit exceeded" })),
        )
        .mount(&server)
        .await;

    let result = client(&server).list_repositories(1).await;

    match result {
        Err(Error::RateLimited { reset_at }) => assert_eq!(
            reset_at,
            Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        ),
        other => panic!("unexpected result: {other:?}"),
    }
}

#[tokio::test]
async fn list_all_stops_on_rate_limit() {
    let server = MockServer::start().await;
    let link = format!(r#"<{}>; rel="next""#, page_link(&server, 2));
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(query_param("page", "1"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("link", link.as_str())
                .set_body_json(json!([repository("octocat", "one")])),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "30"))
        .mount(&server)
        .await;

    let result = client(&server).list_all_repositories().await;

    assert!(matches!(
        result,
        Err(Error::RateLimited { reset_at: Some(_) })
    ));
}

#[tokio::test]
async fn list_reports_unauthorized() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(
            ResponseTemplate::new(401).set_body_json(json!({ "message": "Bad credentials" })),
        )
        .mount(&server)
        .await;

    let result = client(&server).list_repositories(1).await;

    assert!(matches!(result, Err(Error::Unauthorized)));
}

#[tokio::test]
async fn search_sends_query_and_returns_items() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/repositories"))
        .and(query_param("q", "git client"))
        .and(query_param("per_page", "100"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "total_count": 2,
            "incomplete_results": false,
            "items": [repository("octocat", "git-client"), repository("octo-org", "client")]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let repositories = client(&server)
        .search_repositories("  git client ")
        .await
        .unwrap();

    assert_eq!(
        names(&repositories),
        ["octocat/git-client", "octo-org/client"]
    );
}

#[tokio::test]
async fn search_with_blank_query_makes_no_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;

    let repositories = client(&server).search_repositories("   ").await.unwrap();

    assert!(repositories.is_empty());
}

#[tokio::test]
async fn search_reports_rate_limit() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/repositories"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", "1700000000")
                .set_body_json(json!({ "message": "API rate limit exceeded" })),
        )
        .mount(&server)
        .await;

    let result = client(&server).search_repositories("rust").await;

    assert!(matches!(result, Err(Error::RateLimited { .. })));
}

#[tokio::test]
async fn list_refetches_when_not_modified_arrives_without_a_cached_page() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(ResponseTemplate::new(304))
        .with_priority(1)
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("etag", "\"fresh\"")
                .set_body_json(json!([repository("octocat", "fresh")])),
        )
        .with_priority(2)
        .mount(&server)
        .await;

    let page = client(&server).list_repositories(1).await.unwrap();

    assert_eq!(names(&page.repositories), ["octocat/fresh"]);
    let requests = requests_to(&server, "/user/repos").await;
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .iter()
            .all(|request| !request.headers.contains_key("if-none-match"))
    );
}
