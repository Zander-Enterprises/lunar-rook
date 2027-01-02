# ADR 0209: Words appear in the draft while the owner speaks

Extends [ADR 0182](0182-local-dictation.md), which had ruled live words out of scope. Issue #81. Follows the voice section of the approved [design](../../design/rook-v3/v3/DESIGN.md), except for what is listed under "Left out".

## Context

The draft stayed empty until the whole recording was transcribed, so a long dictation was hard to follow. `whisper-cli`, the local speech program, takes a finished file and has no live mode.

## Decision

- **The growing recording is transcribed again and again**, with quick settings (half the context, one guess). Those words are the unfinished _tail_, which the next pass may change.
- **Words settle in pieces**: at a pause once there are 8 seconds, after 2 seconds of silence, and at 12 seconds at the latest. A settled piece gets one careful pass and never changes again. So the work per pass stays the same however long someone speaks, and stopping transcribes only what is left.
- **A failed pass is tried again at the next poll.** After 3 failed passes in a row, live words stop for that recording and only a warning is logged; `LiveWords` has no error field, so the owner learns of it when stopping, which transcribes the rest and reports the error.
- **The language is detected until Whisper is sure of it**, then kept for that dictation. Detecting it doubles the time of a pass. Before, it was also chosen once per recording.
- **Silence, room noise and Whisper's notes about sounds** ("[BLANK_AUDIO]") give no words.
- **Words go in at the caret** where it was when recording began. Each message holds everything heard so far (`LiveWords`), so a late or missed one does no harm.
- **The owner's text wins.** Rook keeps track of which parts of the draft it wrote, through every edit. It replaces only the tail. If the owner changes the tail, or types a letter directly against its last word, it stands as they left it and dictation stops. Words wait while a composed letter is being typed, never land inside a word being typed, and never take the focus.
- **Stop keeps the words and sends nothing.** Cancel takes out only what is still dictated; what the owner typed in between stays. Sending and parking that chat's draft wait until dictation has stopped.
- **Hiding the chat or the popup stops dictation and keeps its words**, since they are already in the draft.

## Measured

`cargo run -p rook-voice --example live_delay -- speech.wav` plays a file at the speed of speech and compares when each word ends with when it appears.

On an AMD Ryzen 7 6800H (processor only, 4 threads, other work running), with Whisper base:

| Speech                          | Median delay | 90% within | Longest | Stopping took |
| ------------------------------- | ------------ | ---------- | ------- | ------------- |
| Radio address, 40 s, few pauses | 1.0 s        | 1.8 s      | 2.6 s   | 1.6 s         |
| Speech, 11 s, long pauses       | 0.8 s        | 2.5 s      | 3.1 s   | 1.6 s         |

On the same PC under heavy load the median was 1.7 s and the longest 6.4 s. A processor that needs longer for a pass shows words in larger, later steps; nothing is lost, since stopping transcribes the rest. About four processor threads are busy while someone speaks.

## Left out

Parts of the design's voice section that issue #81 did not ask for:

- **"Undo dictation" and "Review" after Stop.** Ctrl+Z covers words that arrived while the text box had the focus; cancel works until dictation has stopped.
- **Stopping when the owner switches chats.** Recording goes on for the chat where it began, as in ADR 0182, and the button says so.
- **The status strip and the styled tail.** The microphone button shows the state.

## Rejected

- A program that stays loaded (`whisper-server`) or a streaming engine: a new build or dependency, which needs the owner's approval. It would save loading the model at each pass.
- One careful pass over the whole recording at the end: slower to stop, and it would rewrite words the owner has already read or corrected.
- A read-only draft while dictating: simpler, but the design keeps typed text editable while speaking.
- Styling the tail (dotted underline): a text box can't style part of its text; it needs a second layer behind it.
