# Temporary — Handing over the token

Delete this file once the work is merged.

## Problem

While Git talks to GitHub, the token is in the environment of Git and of every program it starts, including the hooks of the repository. A hook that prints or uploads its environment gives the token away.

Hooks that need the login, such as Git LFS, have to keep working. A hook that runs as the user and looks for the token on purpose can always read the keychain, so this is about not exposing it to everything by default.

## Solution

- The environment only names the user and the host. The askpass program, which is GitRooter itself, reads the token from the keychain when Git asks for the password of that host.
- `HttpsCredential` no longer holds a token.
- Test programs pass their own source for the token.

## Tests

- A `pre-push` hook does not find the token in its environment.
- Fetching, cloning submodules and refusing other hosts work as before.
- The keychain is not read for user names, other hosts or SSH questions.
