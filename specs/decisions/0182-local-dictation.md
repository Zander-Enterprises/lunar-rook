# ADR 0182 — Every microphone dictates locally

Supersedes the cloud voice path kept by [ADR 0165](0165-rook-assistant.md), and with it the Hugging Face condition on voice in [ADR 0134](0134-neutral-palette-and-any-provider.md).

## Context

The main chat sent recordings to Whisper on Hugging Face and needed that sign-in. Canopy already transcribed on this PC with `rook-voice`.

## Decision

- All microphones (main chat, Canopy popup, Canopy session follow-up) use one path: the desktop `voice_*` commands record and run `whisper-cli`, and one front-end state (idle, starting, recording, transcribing, cancelling) drives them. A failure is reported and returns to idle. The cloud command, client and endpoint are removed.
- The target chat is fixed when recording starts. Words are added to its draft and never sent. Voice has no route to approval or question cards.
- One recording at a time: one state per window, and a file lock in the `rook-voice` folder across windows and Canopy.
- Cancel kills the recorder or recognizer and removes the temporary recording.
- The microphone is on the window's PC, so these commands never go to a remote workspace.

## Rejected

- Keeping the cloud path as a fallback: audio would leave the PC without the owner choosing it.
- Building `whisper-cli` for the graphics card: needs a new build of the speech program and the owner's approval. It runs on 4 processor threads.
- Live words while speaking: out of scope (issue #80). Added by [ADR 0209](0209-words-while-speaking.md).
