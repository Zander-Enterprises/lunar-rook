# ADR 0138: Trilium as the Notes screen

Builds on [ADR 0137](0137-nav-bar-and-chat-screen.md).

## Context

The owner keeps notes in their own fork of Trilium Notes and wants the
whole app on a screen of its own here, working without a network.

## Decision

- The fork's **server build runs on this machine** as a child process
  (`crates/moon-notes`), with the Node it ships. The first visit to the
  screen starts it. Later windows share it, and it ends with the window
  that started it; another window's next request starts it again.
- It keeps **its own data folder** (`~/.local/share/lunar-rook/notes`),
  never the Trilium desktop app's: two programs must not write one
  database. The two meet by syncing with the same Trilium server, set up on
  Trilium's own first screen. Its password is typed there and we never see
  it.
- The server listens on a **unix socket in a private folder**, not a port,
  and asks for no login. A small gate on loopback passes on only requests
  that carry a key made for this run, so other users and web pages can't
  read the notes.
- It is shown in a **web view of its own**, laid over the main one with
  `gtk::Overlay`. The page only shows and hides it, and hides it while a
  menu or dialog reaches into its room. Links that leave the notes open in
  the browser.
- **Web view notes get real web views.** The server build shows them in an
  iframe, which many sites refuse and where a site's sign-in may not hold.
  `src-tauri/src/notes/pages.js` empties those iframes and reports where
  they are; the app lays a web view over each, as the desktop app does.
  They share a cookie store of their own, apart from the notes, and step
  aside while a menu or dialog is over them.
- The fork is **not in this repository**. `bun run stage:notes` copies its
  build (290 MB) next to the program. It is AGPL-3.0, which matters to
  whoever hands out a build containing it. Without it the screen says what
  to run.

Linux only for now: the view and the socket are GTK and unix.

## Rejected alternatives

- **An iframe or a browser tab.** Both drop or partition the cookies
  Trilium needs, and the coder's browser tools could read and click
  through the notes.
- **Showing the web version from the owner's server.** It needs the
  network.
- **Opening the desktop app's database.** It would corrupt under two
  writers.

## Limits

The coder can't reach the notes through its browser tools, but its shell
runs as the user and can read the files on disk, as any program can.
