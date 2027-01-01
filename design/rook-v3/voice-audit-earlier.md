# Local live dictation in the chat composer: feasibility audit (read-only)

Verdict: feasible. Local Whisper already exists for the Rook popup. The main chat
still sends audio to Hugging Face. Nothing anywhere does live partial text.
Nothing was run; everything below is from reading source.

## What works today

| Surface                                       | Capture                     | Engine                                 | Result                  |
| --------------------------------------------- | --------------------------- | -------------------------------------- | ----------------------- |
| Main chat composer                            | `pw-record`, else `arecord` | Cloud: HF `whisper-large-v3-turbo`     | record, stop, then text |
| Rook popup and Canopy (`--assistant` process) | same                        | Local: `whisper-cli` + `ggml-base.bin` | record, stop, then text |

Main chat flow:

1. `src/lib/components/CoderPanel.svelte:596` `toggleVoice` -> `ipc.voice.start` (`src/lib/ipc.ts:388`, desktop-local).
2. `src-tauri/src/commands/voice.rs:65` spawns the recorder, 16 kHz mono WAV in a temp dir.
3. `voice_stop` (`voice.rs:98`): SIGINT, drop clips with RMS < 100, return base64 WAV. Only the `--assistant` process gets a local recognizer (`voice.rs:69`).
4. `ipc.coder.transcribe` -> `crates/moon-app/src/coder.rs:966` -> `runner.rs:2298` -> `inference.rs:1778` (HF token, URL in `defaults.rs:62`). This goes through the workspace core, so a remote workspace receives the audio too.
5. `insertDictation` (`CoderPanel.svelte:630`) inserts at the caret. It never sends.

Local engine: `crates/rook-voice/src/lib.rs`. One subprocess per clip, 120 s timeout,
`-l auto`, files in `~/.local/share/rook-voice/`. Built by `scripts/setup-rook-voice.sh`
(whisper.cpp v1.8.2 pinned by commit, CPU build, model checksummed). Whether it is
installed on any PC was not checked.

- Devices: system default input only; no picker.
- Streaming: none. No VAD (voice activity detection, finding where speech starts and stops).
- Platforms: Linux only. The companion app has no voice.
- Permissions: no webview mic prompt, since capture is a native subprocess. OS-level access only.
- Preferences: none. Engine, model and language are hardcoded.
- Specs: `specs/coder.md:2271-2283` describes the cloud path and rejects local Whisper (download, CPU load) and cpal (ALSA headers). ADR 0165 keeps the standard chat on that path. A new ADR must supersede this. `protocol.md`, `architecture.md`, `frontend.md` say nothing about voice.

## Gaps in the current composer (from reading; not reproduced)

1. Transcript goes to whatever chat is visible when it returns, not the one it was dictated in (drafts are per session, `coder.svelte.ts:1862`).
2. If the composer is unmounted by then, the text is silently dropped (`:631`).
3. `CoderPanel` stays mounted when hidden (`CoderColumn.svelte:37`), so the mic can stay on out of sight. Its Escape handler is window-wide.
4. No cancel while transcribing. No maximum recording length. No cancel on component destroy.
5. A recorder that fails after spawning (no device, denied) is likely reported as "Didn't hear anything": an unparsable WAV counts as silence (`voice.rs:106`).
6. Send and the Go / Ship it / Show me buttons stay active while recording.
7. The mic is hidden without HF sign-in (`CoderPanel.svelte:3595`). A local path must not be.

## Options for "live"

Engine facts beyond this repo are from memory, not verified (no network).

| Option                                                                                             | New dependency / download  | Note                                                                          |
| -------------------------------------------------------------------------------------------------- | -------------------------- | ----------------------------------------------------------------------------- |
| **A (recommended first)**: re-run `whisper-cli` on the growing audio every 1-2 s, commit at pauses | none beyond existing setup | Simple. Reloads the model each pass; CPU cost may be too high. Measure first. |
| B: `whisper-server` from the same pinned source, model stays loaded                                | setup script change        | Opens a localhost port (ask-first). Use if A is too slow.                     |
| C: `whisper-rs` linked into the app                                                                | new crate, C++ build       | Heavier build, same model family.                                             |
| D: streaming engine (sherpa-onnx, Vosk)                                                            | new library and model      | True word-by-word partials; likely weaker punctuation/multilingual.           |

`whisper-stream` is not suggested: it needs SDL2 and does its own capture.

## Design rules

- Interim text shows in a strip above the textarea, never in `coder.draft`. Only final text is inserted, once, as one undo step. Typing during dictation stays safe.
- Each recording carries the origin session id and a sequence number; late or cancelled results are discarded.
- Final text goes to the origin session's draft.
- Voice never calls `send`. Send and nudge buttons disabled while recording or finalizing (owner to confirm).
- Local failure never falls back to the cloud.
- Capture and recognition stay desktop-local Tauri commands, not the workspace core (precedent ADR 0165).
- Popup and Canopy share `voice_stop`; changing its contract means updating all three callers.

## Settings entry point

`NavBar.svelte:59` and the command `Settings: Open` call `coder.openSettings()`;
`App.svelte:646` shows `CoderModelSettingsModal.svelte`, which already has a left
list (`PAGES`, default `Models`). General-first: add `General` (and `Voice`) there
and make it the default. `openSettings()` needs a page argument, because the model
menu's "edit list" and the "model settings" error button expect `Models`.
A voice preference belongs in `AppState` (ADR 0006,
`crates/moon-protocol/src/app_state.rs`). Add none until there is a real choice.

The mockup's voice is simulated: it shows states and layout, and says nothing
about latency, accuracy, capture or errors.

## Needs explicit approval

- Running `scripts/setup-rook-voice.sh`: git clone, model download (base, roughly 150 MB), CMake build, install to `~/.local/share`.
- Any microphone test.
- Another model, VAD model, crate or engine; a GPU build; a localhost server.
- Schema/config changes: `AppState` field and generated TS types, setup script, `Cargo.toml`.
- Spec/ADR edits, commits, branches.

## Test plan (synthetic only; no saved test-plan files)

- Draft: typed text, selection and caret survive start, interim updates, cancel and error; undo removes only the dictation.
- Interim/final: interim never enters the draft; final inserted once; out-of-order and post-cancel results ignored; session switch and hidden screen.
- Cancel: during starting, recording, finalizing; Escape; destroy. Recorder and recognizer processes end, temp dir removed.
- Errors: no recorder, no device, recorder exits early, model missing, non-zero exit, timeout, silence, `[BLANK_AUDIO]`.
- Local only: with a fake recognizer, `coder_transcribe` is never called, including on failure; works signed out.
- No auto-send: `send` never called by any voice path.
- Privacy: no transcript or audio in logs or error strings.
- Rust: fake recorder and recognizer scripts; keep `voice.rs` and `rook-voice` tests. UI: happy-dom component tests (no `execCommand`, so test the fallback; undo needs a manual check). No composer voice tests exist today.
- Critical code (audio is private): all branches, independent review.

## Owner questions

1. Must words appear while you speak, or is phrase-by-phrase after each pause enough?
2. Replace cloud dictation with local only? (Recommended: yes.)
3. Which languages? English only allows a faster, better small model.
4. Which PCs must run it, and do they have a usable GPU?
5. While recording, should Send be disabled? (Recommended: yes.)

## Slices (riskiest first; after plan approval)

1. **Speed is known.** Run setup (approved), time `whisper-cli` on the public sample at 2, 5, 15, 30 s. Check: a table, and A or B chosen. No app code.
2. **Main chat dictates locally.** Record-then-transcribe through `rook-voice`, identity gate removed, setup error shown, new ADR and `coder.md` update. Check: fake-recognizer tests; one approved mic test.
3. **Interim text is visible without touching the draft.** Scripted partials first. Check: component tests for preservation and no send.
4. **Real partials replace the script.** Option from slice 1, pause commits. Check: fixture audio through the real engine.
5. **Recording cannot leak or linger.** Origin session, cancel at every stage, hidden screen, length cap, device errors.
6. **Settings opens on General with a Voice page** showing local recognizer status. Check: every existing `openSettings` caller still lands on the right page.

Out of scope: companion, Windows/macOS, device picker, voice commands, speech output, auto-send.
