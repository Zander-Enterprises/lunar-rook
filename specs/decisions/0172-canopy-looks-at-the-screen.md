# ADR 0172 — Canopy looks at the screen

## Context

Canopy ([ADR 0165](0165-rook-assistant.md), [ADR 0166](0166-canopy-local-permissions.md)) is the PC-wide assistant, but it cannot see what the owner sees. Computer-use assistants do. A screenshot shows whatever is open: passwords, private chats, games. So the first step is a look the owner asks for each time, read only by a model on this PC. Acting on the screen is a later, separate decision.

## Decision

**Canopy can look, once per request.** The tool `look_at_screen` (`crates/moon-coder/src/look.rs`) is offered only to the Canopy process (`moon-desktop --assistant`), never to IDE chats or sub-agents. A Look button in the popup sends a plain request, and the model calls the tool. Every call asks the owner through the host gate's card ([ADR 0142](0142-commands-ask-on-the-host.md)). The card has no "for this chat" answer, so there is never a standing yes. No timer, no watching.

**Local only.** The picture goes to Canopy's own chat model, and only if that model runs on this PC: an OpenAI-compatible provider whose address is loopback (`localhost`, `127.0.0.1`, `::1`), not an Ollama `-cloud` model, with no proxy and no redirects. Any hosted route, ChatGPT, Claude, OpenCode or the Hugging Face router is refused with the reason. A model the catalog says cannot read images, or none chosen, is reported as "no local vision model". The description comes back as text to the same local model, so screen content never reaches a hosted one.

**Refusals, checked before the owner is asked and again before the capture.** Under Hyprland (`hyprctl clients -j`, `monitors -j`) every mapped, visible window on a shown workspace counts, since a picture shows all of them. Refused when any is fullscreen (games, video), or its class or title looks like a password prompt (polkit, pinentry, keyring, 1Password, Bitwarden, KeePassXC, "password", "passphrase", "authentication required"). Refused when not on Hyprland or when `grim` is missing. Canopy's own window is ignored.

**What is captured.** `window` (default) is the window used before Canopy (lowest `focusHistoryID` that is not Canopy), `screen` is the focused monitor. `grim` runs in the workspace core, never the UI.

**The picture is not kept.** `grim` writes into a fresh mode 0700 directory under the app's temp dir. The file is read and the directory deleted before the model is asked, also on failure. Pixels are never logged or sent anywhere but the loopback server. The text description is stored in the Canopy chat like any answer.

## Acting on the screen, later

Not built. Reading the screen through AT-SPI (the accessibility tree) gives named buttons and fields, which beats guessing pixels, but it works only in apps that expose it. Input on Wayland needs the RemoteDesktop portal, which asks the owner per session. Acting would stay inside its own workspace (a window or workspace the owner hands over), ask before deletes and settings changes, and use the same one-time approval cards. It gets its own ADR.

## Rejected alternatives

- **Cloud vision.** Better models, but the owner decided screens never leave the PC.
- **Continuous capture.** Needs standing consent and records everything. A look is asked for.
- **Remember a yes for the chat.** Same as continuous capture, one step removed.
- **Capture while Canopy has focus.** `hyprctl activewindow` is Canopy itself, so the previous window is used.
- **Pipe `grim` to memory.** Stronger on paper, but the owner's rule names a temp dir and deletion, and it is testable.
- **Pick a vision model automatically from Ollama.** Another network call and a hidden choice; the owner picks Canopy's model.

## Limits

Tried with a mocked local model only, not a real Ollama. The window rules are substring matches and can both over- and under-refuse.
