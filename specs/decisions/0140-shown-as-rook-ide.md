# 0140 — The app is shown as "Rook IDE"

## Context

The app is becoming part of lunar-rook. People should see one name and one mark, without losing data or sign-ins.

## Decision

- Everything a person reads says "Rook IDE".
- Internal names stay `moon-ide`: bundle identifier, config / data / runtime folders, keyring service, binaries, crates, sockets, container and image names, session markers, log prefixes, and names registered with outside services (OAuth client, user agents, `client_uri`, buckets). Changing them would orphan stored state and sign-ins, or break a lookup.
- Tauri's `productName` stays `moon-ide`. It names the package, the Linux resource folder the bundled bridge is read from, and the desktop file that notifications refer to. The shown name comes from the window title, a desktop entry template (`src-tauri/linux/app.desktop`) and `src-tauri/Info.plist`.

## Rejected

- Renaming everything with a migration: much code for no visible gain, and a failed one costs the user their sessions.
- Changing `productName` only: moves installed paths.
