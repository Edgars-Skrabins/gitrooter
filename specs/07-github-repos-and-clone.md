# 07 — GitHub repositories and clone

Crates: `gitrooter-github` (API), `gitrooter-app` (clone orchestration)

## Goal

List the signed-in user's GitHub repositories and clone one to a chosen folder, then register it in the launcher.

## API (gitrooter-github)

```rust
pub struct GitHubClient;
impl GitHubClient {
    pub fn new(config: GitHubConfig, token: SecretToken) -> Self;
    pub async fn list_repositories(&self, page: u32) -> Result<RepositoryPage>;
    pub async fn search_repositories(&self, query: &str) -> Result<Vec<RemoteRepository>>;
}
```

- `list_repositories` calls `GET /user/repos?affiliation=owner,collaborator,organization_member&sort=pushed&per_page=100`, following `Link` headers.
- `RemoteRepository`: full name, owner login, name, description, `is_private`, `is_fork`, default branch, clone URLs (HTTPS and SSH), pushed-at time, language, stargazers.
- Handles rate limits (`RateLimited`) and ETag caching per page in memory.

## Clone orchestration (gitrooter-app)

- A `CloneService` takes a `RemoteRepository` or a raw URL and a destination folder, calls `gitrooter_git::clone` on a blocking task with the GitHub token supplied through the askpass helper (spec 03) for `github.com` HTTPS URLs, and reports progress to the UI.
- The default destination root is a setting (spec 08), defaulting to `~/source/repos` on Windows and `~/src` elsewhere; the final folder is `<root>/<repo name>`, with a numeric suffix if it already exists.
- On success the repository is added to the registry (spec 08). On failure the partial folder is removed.
- Cancellation kills the Git process and removes the partial folder.

## Tests

- `wiremock` tests for listing, pagination and rate limits.
- Clone orchestration tested against a local bare repository URL.

## Acceptance criteria

- All of the user's repositories are listed, including organization ones.
- Clone with progress, cancel and failure cleanup works.
