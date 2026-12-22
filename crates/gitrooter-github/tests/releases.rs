mod support;

use gitrooter_github::{GitHubAuth, GitHubConfig, ReleaseFeed, RepositoryName};
use serde_json::json;
use support::MemoryTokenStore;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn feed(server: &MockServer) -> ReleaseFeed {
    let config = GitHubConfig {
        api_base: server.uri(),
    };
    GitHubAuth::new(config, Box::new(MemoryTokenStore::new())).releases()
}

fn hello() -> RepositoryName {
    RepositoryName::new("octocat", "hello")
}

#[tokio::test]
async fn the_latest_release_can_be_downloaded_without_a_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/octocat/hello/releases/latest"))
        .and(|request: &Request| !request.headers.contains_key("authorization"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "tag_name": "v1.2.3",
            "html_url": "https://github.com/octocat/hello/releases/tag/v1.2.3",
            "assets": [{
                "name": "hello.exe",
                "browser_download_url": format!("{}/files/hello.exe", server.uri()),
                "size": 5,
                "digest": "sha256:abc"
            }]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/files/hello.exe"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"hello"))
        .mount(&server)
        .await;
    let feed = feed(&server);
    let release = feed.latest(&hello()).await.unwrap().unwrap();
    assert_eq!(release.tag, "v1.2.3");
    assert_eq!(release.assets[0].digest.as_deref(), Some("sha256:abc"));
    let mut download = feed.download(&release.assets[0]).await.unwrap();
    let mut received = Vec::new();
    while let Some(chunk) = download.chunk().await.unwrap() {
        received.extend(chunk);
    }
    assert_eq!(received, b"hello");
}

#[tokio::test]
async fn a_repository_without_releases_has_no_latest_release() {
    let server = MockServer::start().await;
    assert_eq!(feed(&server).latest(&hello()).await.unwrap(), None);
}
