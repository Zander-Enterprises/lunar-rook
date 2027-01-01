# Local live dictation in the chat composer: source audit

Read-only. Nothing was run, installed or downloaded, and no mic, model cache or user
data was touched. No production work is authorized.

**Verdict:** local recognition can be reused from the Rook popup. The main composer
is batch and cloud today. **Live-text performance is unmeasured.** Re-decoding
snapshots of a growing recording is **not native streaming**: each pass transcribes
a finished file from scratch, and earlier words can change between passes.

## Today

| Surface                          | Engine                                                | Behavior           |
| -------------------------------- | ----------------------------------------------------- | ------------------ |
| Main composer                    | HF `whisper-large-v3-turbo` (cloud, needs HF sign-in) | record, stop, text |
| Popup and Canopy (`--assistant`) | local `rook-voice`                                    | record, stop, text |

Main path: `CoderPanel.svelte:596` -> `voice.rs:65` (`voice_start`) -> `voice.rs:98`
(`voice_stop`, returns base64 WAV) -> `moon-app/src/coder.rs:966` ->
`moon-coder/src/inference.rs:1778` (URL in `defaults.rs:62`) ->
`CoderPanel.svelte:630` inserts at the caret. No send.

## Local model already in source

- **Model:** `ggml-base.bin`, the multilingual Whisper base model.
- **Path:** `<local data dir>/rook-voice/{whisper-cli,ggml-base.bin}`, normally `~/.local/share/rook-voice/` (`crates/rook-voice/src/lib.rs`). Not inspected, so installation state is unknown.
- **Setup:** manual, `bash scripts/setup-rook-voice.sh` (README:235). Clones whisper.cpp `v1.8.2` and checks the commit, builds static `whisper-cli` with CMake (no GPU flags), downloads the model from `huggingface.co/ggerganov/whisper.cpp` and checks SHA-256, tests the bundled `jfk.wav` sample, installs. Needs git, CMake, a C++ compiler and curl. Nothing downloads at app runtime.
- **Missing setup:** `voice_start` fails in the popup with "Local speech recognition needs setup. Run bash scripts/setup-rook-voice.sh in Rook."
- **Defaults:** `-nt -np -l auto` (no timestamps, no extra prints, detect language), 120 s timeout, process killed on drop, output whitespace collapsed. Threads and other settings are whisper.cpp's own defaults.
- **Languages:** automatic detection across the multilingual model. No selector. Per-language quality and the exact language list were not verified.
- **Build link:** `src-tauri` already depends on `rook-voice`.

## Capture and permission

- `pw-record`, falling back to `arecord` only if `pw-record` is not found. System default input, 16 kHz mono 16-bit, `input.wav` in a `rook-voice-*` temp directory.
- One recording per process. No device picker, VAD (speech start/stop detection) or length limit.
- No in-app or webview permission step: a native subprocess uses OS audio access.
- Linux recorders only. The companion app has no voice.
- Clips with RMS below 100 are treated as silence and return empty text.

## Cancel and errors

| Case                                  | Today                                                                            |
| ------------------------------------- | -------------------------------------------------------------------------------- |
| Esc while recording                   | `voice_cancel` kills the recorder; temp directory dropped                        |
| Cancel while starting or transcribing | none in the main composer                                                        |
| Popup hidden or unmounted             | cancels an active recording                                                      |
| Stop                                  | SIGINT, 3 s wait, then kill                                                      |
| No recorder installed                 | explicit error                                                                   |
| No device, recorder exits early       | likely "Didn't hear anything" (unparsable WAV counts as silence, `voice.rs:106`) |
| Recognizer fails or times out         | error returned, no transcript                                                    |

Composer risks (from reading, not reproduced): text can land in another chat, or be
dropped if the composer is gone; recording can continue while the chat is hidden;
Send, Later, Go, Ship it and Show me are not tied to voice state; mic is hidden
without HF sign-in.

**Existing tests**

- `voice.rs`: `rms_tells_speech_from_silence`.
- `rook-voice`: `a_missing_or_failed_recognizer_never_returns_a_transcript`.
- `rook-assistant.test.ts`: parsing of typed and dictated commands (text only).
- None found for recording start/stop/cancel, timeout, or composer voice UI.

**Needed:** fake recorder and recognizer; cancel at start, record and finalize;
Escape and teardown; no device, early exit, missing model, non-zero exit, timeout,
silence; chat switch and late results; draft and caret preserved; no `send`; no
cloud call; no text or audio in logs; no leftover process or temp file.

## Editing while dictating: proposed tradeoff, not a settled requirement

The design wants partial text in the composer, and Stop finalizes without sending.

**Minimal recommendation:** composer read-only during capture and finalizing.
Partials are drawn in an overlay that looks like composer text; `coder.draft` is
untouched. On Stop, insert the final text once. Cancel or error just removes the
overlay. Disable all send and park actions meanwhile. Native undo survives
(`CoderPanel.svelte:2030` explains why direct value writes destroy it).

**If editable-while-dictating is kept (Astra design):**

- An end-of-text-only overlay is not enough once text is typed around the insertion point; partials likely need to live in the textarea as a tracked range.
- The range must move with every edit, paste, undo and attachment-chip change.
- Edits inside the partial need a rule. Suggested: the user's edit wins and that span is no longer replaced.
- Cancel removes only the dictated range, never restores an old snapshot, so typed edits survive.
- Native undo history is affected and needs its own handling and manual check.
- Partials enter the textarea value, so sending and parking must still be blocked or strip them.
- Materially more state and tests.

## Approval needed

For the minimal path (snapshot re-decoding) **no config or dependency file change
is expected**: no `Cargo.toml`, `tauri.conf.json`, `AppState` or script edit.

Approval is needed to: run the setup script (clone, model download of roughly
150 MB, build, install); use a mic; write any production code; edit `specs/coder.md`
and add an ADR superseding the cloud path (ADR 0165 keeps it); commit.

Only if scope grows: setup script (`whisper-server`, GPU build), `Cargo.toml` (new
engine), `app_state.rs` and generated types (saved voice preference), any other
model download.

## Slices (after plan approval)

1. **Composer dictates locally, record then text.** Route the main chat to `rook-voice` without HF sign-in or cloud fallback; bind to the origin chat; cancel at every stage; block sends; show setup and device errors. Also time `whisper-cli` on the public sample at several lengths. Done: fake-process and component tests, one approved mic test, a timing table.
2. **Partials appear in the composer, scripted.** Overlay with fake updates. Done: draft, caret and undo preserved; Stop inserts once; nothing sends.
3. **Partials are real, if slice 1 timing allows.** Re-decode snapshots, one pass at a time, then a final full pass. Done: fixture audio through the real engine, measured delay, no late updates after cancel. If too slow, stop and propose a persistent model or a streaming engine.

## Open for the owner

Editable or read-only while dictating; replace cloud or keep both (recommended:
replace); required languages; target PCs and GPU; how much delay is acceptable.
