# 06 — GitHub device-flow auth

Crate: `gitrooter-github`

## Goal

Sign in to GitHub with the OAuth device flow, keep the token in the OS keychain, and expose the signed-in account.

## Configuration

- The OAuth App client ID comes from the build-time environment variable `GITROOTER_GITHUB_CLIENT_ID` (read with `option_env!`), falling back to the placeholder `"GITROOTER_CLIENT_ID_UNSET"`. When unset, `sign_in` returns `Error::ClientIdNotConfigured`, which the UI shows as a clear message.
- Scopes: `repo read:user user:email`.
- The API base URL is configurable for tests (`GitHubConfig { api_base, oauth_base, client_id }`).

## API

```rust
pub struct GitHubAuth;
impl GitHubAuth {
    pub fn new(config: GitHubConfig, store: Box<dyn TokenStore>) -> Self;
    pub async fn start_device_flow(&self) -> Result<DeviceCode>;
    pub async fn poll_for_token(&self, code: &DeviceCode, cancel: CancellationToken) -> Result<Account>;
    pub async fn current_account(&self) -> Result<Option<Account>>;
    pub async fn sign_out(&self) -> Result<()>;
    pub fn token(&self) -> Result<Option<SecretToken>>;
}
```

- `DeviceCode`: `user_code`, `verification_uri`, `expires_in`, `interval`, and the internal device code.
- `poll_for_token` follows the spec: waits `interval`, handles `authorization_pending`, increases the interval by 5 s on `slow_down`, stops on `expired_token` and `access_denied`, and honours cancellation.
- On success it fetches `GET /user` and stores the token and account.
- `Account`: login, display name, avatar URL, id.
- `current_account` validates the stored token with `GET /user`; a 401 clears it and returns `None`.

## Token storage

- `TokenStore` trait with `KeyringTokenStore` (service `gitrooter`, entry `github:<account id>`, plus an entry recording the active account) and `MemoryTokenStore` for tests.
- `SecretToken` wraps the string, does not implement `Debug` or `Display` that print it, and zeroes memory on drop (`zeroize`).
- The token is never logged.

## Errors

`ClientIdNotConfigured`, `Network`, `Expired`, `AccessDenied`, `Cancelled`, `Unauthorized`, `RateLimited { reset_at }`, `Keychain`, `Api { status, message }`.

## Tests

Mock HTTP server (`wiremock`) covers device code request, pending then success, `slow_down`, expiry, denial, cancellation, token validation and sign-out with `MemoryTokenStore`.

## Acceptance criteria

- Full device flow works against the mock server; token only ever lives in the `TokenStore`.
- Clippy clean, no token in any log or error message.
