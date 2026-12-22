# Temporary — Command line and updates

Delete this file once the work is merged.

## Goal

Open a repository from a terminal with `gitrooter .`, and update the app with one button.

## Command line

- The installer has a "Command line" page with one checkbox, "Add GitRooter to PATH". It is ticked the first time and remembers the last choice. The portable app has no such option.
- The change is for the current user only. It works in terminals opened afterwards.
- Installers limit the length of texts and could cut off a long `PATH`, so the installer asks the app to do it: `gitrooter --add-to-path` and `gitrooter --remove-from-path`. Everything else in `PATH` stays as it was, including its registry type.
- Uninstalling removes the entry.
- An unattended installation leaves `PATH` alone unless it gets `/ADDTOPATH`.
- `gitrooter <folder>` opens the repository that contains the folder. When there is none, the launcher opens and says so. `gitrooter` alone opens the launcher.
- The terminal is free again right away.

## One running app

- The first start holds a lock file in the data folder and listens on a local port. The port and a random token are in a second file.
- A later start sends its folder there and exits. The running app opens the window and brings it to the front.
- If the running app does not answer, the second start says so and exits. It never loads the settings.
- Another `GITROOTER_CONFIG_DIR` is another app.

## Updates

- The app asks GitHub for the newest release when it starts and every six hours. No token is sent. A setting turns this off. Failures of these checks only go to the log.
- "Check for updates" in Settings, About asks right away and shows the result.
- A newer version shows "Update to x.y.z" in the launcher and one notice in a repository window.
- The update dialog downloads the file, compares its SHA-256 with the one GitHub lists, waits for running work, closes the app, updates it and starts it again.
- The installed app runs the new installer unattended. The portable app replaces its own file and puts the old one back if that fails.
- Without a fitting file or checksum the dialog only links to the release page.

## Tests

- GitHub: newest release, no release, download.
- App: comparing versions, choosing the file, a wrong checksum, replacing the portable file, editing `PATH`, handing over to the running app.
- Window: a newer version is offered.
- By hand: installer with and without the option, uninstaller, an update of both kinds.
