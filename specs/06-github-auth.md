# 06 — GitHub access token

Crate: `gitrooter-github`

## Goal

Sign in to GitHub with a personal access token, keep it in the OS keychain, and expose the signed-in account. Remotes with an SSH address use the user's own SSH keys and need no sign-in. Signing in through the browser (OAuth) is not supported for now.

## API

```rust
pub struct GitHubAuth;
impl GitHubAuth {
    pub fn new(config: GitHubConfig, store: Box<dyn TokenStore>) -> Self;
    pub async fn sign_in(&self, token: SecretToken) -> Result<Account>;
    pub async fn current_account(&self) -> Result<Option<Account>>;
    pub async fn sign_out(&self) -> Result<()>;
    pub fn token(&self) -> Result<Option<SecretToken>>;
}
```

- `sign_in` checks the token with `GET /user` and stores it only when GitHub accepts it.
- `Account`: login, display name, avatar URL, id.
- `current_account` validates the stored token with `GET /user`; a 401 clears it and returns `None`.
- The API base URL is configurable for tests (`GitHubConfig { api_base }`).

## Token storage

- `TokenStore` trait with `KeyringTokenStore` (service `gitrooter`, entry `github:<account id>`, plus an entry recording the active account) and `MemoryTokenStore` for tests.
- `SecretToken` wraps the string, does not implement `Debug` or `Display` that print it, and zeroes memory on drop (`zeroize`).
- The token is never logged.

## Errors

`Network`, `Unauthorized`, `RateLimited { reset_at }`, `Keychain`, `Api { status, message }`.

## Tests

Mock HTTP server (`wiremock`) covers accepted and refused tokens, token validation and sign-out with `MemoryTokenStore`.
