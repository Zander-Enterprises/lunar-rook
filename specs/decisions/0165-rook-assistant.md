# ADR 0165 — Rook assistant popup and local speech

Extended by [ADR 0170](0170-canopy-oversees-sessions.md): the popup's chat oversees sessions with a digest instead of a preview. [ADR 0182](0182-local-dictation.md) gives every chat box this local speech path.

## Context

The owner wants to steer Rook sessions across PCs without moving the active chat or sending microphone recordings off the desktop. The editor, navigation and normal startup should stay as they are.

## Decision

Launch a small, floating chat with `moon-desktop --assistant`. On Omarchy's Hyprland, the installer binds Super+R to this command in `~/.config/hypr/rook-ide.lua`, loaded from `hyprland.lua` with `pcall` so a removed file cannot stop Hyprland from starting. A Super+R the user already bound is left alone, and the installer prints the command instead. The same command recalls a hidden popup or dismisses a visible one. Escape dismisses it from chat. Use a dedicated lock and scratch history outside the workspace catalog. Skip workspace restore, window geometry persistence, tray indicators, bridge startup and compose auto-resume. Keep NDER typography and color scoped to the popup.

Start with a floating input pill. Size the transparent window to its contents as the conversation grows. Folding the transcript preserves chat and draft. Skip automatic title generation to avoid forwarding bubble conversations to the IDE title model. The IDE's local Models page stores an optional account and model together. Apply it to the popup session only and check it again before sending. A missing selected account must block sending until the user chooses a working account.

`rook-voice` runs multilingual Whisper on the desktop. The popup places the transcript into an editable draft. Only a deliberate send routes the message to the configured Rook provider or selected session. There is no hosted speech fallback in the popup. The standard chat keeps its existing voice path.

`rook-assistant` groups sessions by machine and workspace. Opening a live row requests a short preview of the latest answer. A follow-up goes to that session as a user message. Stopping a turn asks first. Local commands such as “show running sessions” or “tell session release to rerun tests” can filter the list and prepare a draft. Adding a status to the chat is explicit.

## Alternatives and limits

- Reuse desktop companion RPC with explicit session IDs. A separate owner-only socket outside the container mount lets headless workspaces stay attached to their clients.
- Use configured SSH targets, including Tailscale names. Network membership alone grants no control. The remote host needs a matching `moon-remote` on its login PATH. Other programs' sessions are outside this protocol.
- Closed workspaces expose saved project summaries only. A live process is required to inspect, steer or stop. A timeout is not proof of failure, so never resend automatically.
