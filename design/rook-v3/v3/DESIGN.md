# Rook v3 — visual design specification

Design handoff for Claude’s standalone Atlas mockup. No implementation or integration code. Fictional data only. Preserve v2 functionality; reorganize controls rather than removing them.

Inspected: v2 index.html/style.css and targeted script.js sections; specs/frontend.md; src/styles.css; CoderModelSettingsModal.svelte; settings page control headings; ScmPanel.svelte controls and commit/selection behavior.

## Direction

Rook is an agent working on code, not a dashboard. Editor and working transcript remain the largest uninterrupted surfaces. Settings moves from general to intricate in a left-hand section list. Git answers: Where am I? What changed? What will I commit? What needs publishing?

Reject smaller type, settings card grids, a commit dashboard crammed into 260px, metallic gradients, and Desk as the default destination.

## 1. Shared visual system

| Token          | Value   | Use                                                 |
| -------------- | ------- | --------------------------------------------------- |
| Canvas         | #000000 | Editor, transcript, overall background              |
| Chrome         | #040405 | Navigation, sidebar, status, settings navigation    |
| Surface        | #0b0c0e | Composer, settings content, commit form             |
| Raised         | #141518 | Menus, inputs, modest user-message background       |
| Hover          | #1b1d21 | Hover only                                          |
| Selected       | #202329 | Selected rows, not entire panels                    |
| Text           | #f6f8fb | Primary text                                        |
| Silver         | #aeb1bb | Secondary text and useful icons                     |
| Silver line    | #adb0b6 | Checkbox outlines and small essential control edges |
| Muted          | #969aa4 | Metadata, still 13px                                |
| Hairline       | #28292d | Region separation                                   |
| Control edge   | #555b65 | Interactive boundaries                              |
| Current / Rook | #9eeab7 | Mint current-section and active-task markers        |
| Focus / Ponder | #b9d7ff | Keyboard focus and links                            |
| Wonder         | #c1b3ff | Optional workspace identity; syntax keywords        |
| Warning        | #e8c58e | Pending attention, conflict banner                  |
| Danger         | #f0a1aa | Destructive actions and failures                    |

Workspace identity is independent of focus, current navigation and semantic state. Atlas uses Wonder lavender on its workspace mark/project identifier only. Active editor tabs are neutral with a mint 2px marker; focus stays blue. Success may use mint but always includes check icon/text. Silver is flat useful chrome, not gloss. Avoid colored panel backgrounds.

Diff additions: #102018 background and mint plus sign. Deletions: #29171d and rose minus sign. Changed-character patches: #224732 / #542a37. Syntax: lavender keywords, blue functions, mint strings, warm numbers, silver punctuation.

Existing local Geist and Geist Mono. UI, metadata, badges, shortcuts and code: 13px; UI line-height 20px, code 22px. Prose: 14px/23px. Section titles: 15px/22px medium; dialog title: 18px/26px. No 11px/12px squeeze exceptions. Weights 400 body, 550 controls, 600 headings. No uppercase micro-labels.

Spacing: 4/8/12/16/24/32px. Chrome buttons 28px high; settings inputs/buttons 32px; menus and section rows 36px. Icons 16px, 1.5px strokes, 28px minimum hit area. Checkbox 16px within 28px target. Radius 4px controls, 6px composer, 8px dialog. Borders 1px; focus 2px blue with 2px offset. Check text contrast at 4.5:1 and essential controls/focus at 3:1 during implementation; decorative hairlines must not be the only interactive cue.

### Shell

Full viewport, no presentation margins/frame. Navigation 36px; status 24px. Sidebar starts 260px; editor minimum 320px; agent starts 440px. Preserve draggable/keyboard dividers, reset, panel visibility and bottom-panel resizing. Do not shrink fonts at narrow widths; use existing panel toggles or overflow. At 1280px the editor receives roughly 570px after dividers.

Preserve workspace/editor/focused-chat/Desk/inbox/Local Rook/settings/command navigation; file tree/filter/actions; editor tabs/menus/source/diff/preview/graph/splits/browser/selection-to-agent; terminal/logs/diagnostics/ports/host-container targets; theme/status controls.

Agent retains Chat/Sessions, new session, title/actions, identity/model/usage, shell/worktree/trace, transcript search, message actions, tool expansions, plan, attachments, jump-to-latest, Go, Ship it, Show me, Later and conditional Stop. Above composer: mint marker + “Working on code” with task text. No giant activity heading. Tools silver, failures explicit. Voice Stop is labeled “Stop dictation” and never replaces agent Stop.

## 2. Settings

### Geometry and navigation

960×720px centered dialog, capped at viewport minus 32px. Header 56px: Settings + Close. Body: persistent 208px left navigation, right hairline; one scrolling content pane with 32px padding. Footer 40px: scope/save feedback + “Prototype · resets on refresh”. Navigation scrolls independently. Below 760px viewport width, navigation is 176px, content padding 20px, fields stack. Never turn sections into top tabs.

Global gear opens General first. Context links may deep-link without hiding navigation. Selected row: selected background, white text, mint 2px leading bar; others silver. Keyboard focus differs from selection. Preserve drafts when switching pages. Close/Escape restores opener focus; explicit unsaved forms require a discard warning.

Vertical order, 12px gaps between groups:

- General; Appearance & editor.
- Models; Jobs; Accounts; Voice input.
- Instructions; Memory; Skills; Tools.
- Desk; Advanced.

### Pages and retained controls

| Page                | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| General             | Short orientation, then rows: Appearance → current theme / Edit appearance; Default chat model → sample model / Choose model; Voice input → Not connected in prototype / Set up voice; Workspace → Atlas/current shell target / existing target control. These link to canonical settings, not duplicate writable values.                                                                                                                                       |
| Appearance & editor | Existing theme and editor settings. Prototype defaults: UI/code 13px, prose 14px. Do not invent settings merely to fill the page; keep shell controls too.                                                                                                                                                                                                                                                                                                      |
| Models              | Existing model list/default/remove; add/search model flow; provider/account route; existing model-specific fields. List plus selected-item detail, not cards.                                                                                                                                                                                                                                                                                                   |
| Jobs                | Existing job selector/model assignments/add/remove/overrides. Keep Jobs name; do not imply scheduled tasks.                                                                                                                                                                                                                                                                                                                                                     |
| Accounts            | Existing account/server list, add/edit/sign-in/remove routes, endpoint/credential/limit fields where applicable. Fictional placeholders only; no actual credential entry or authentication. State says Example, not Connected.                                                                                                                                                                                                                                  |
| Voice input         | Local transcription intent; input-device selector, local-model slot, explicit microphone-permission action and Preview dictation. Language selector only if speech audit supports it. Model default: No local model connected. Setup remains illustrative; no engine, download or hardware promises.                                                                                                                                                            |
| Instructions        | Existing editor, source/scope and save controls.                                                                                                                                                                                                                                                                                                                                                                                                                |
| Memory              | Existing list, project/scope details and deletion controls; sample records.                                                                                                                                                                                                                                                                                                                                                                                     |
| Skills              | Existing enable/details/remove and repository/add-discovery flow; simulated, never fetched.                                                                                                                                                                                                                                                                                                                                                                     |
| Tools               | Existing web-search credentials, workspace integrations and MCP server list/add/edit/toggle controls. Reveal configuration after choosing integration; do not replace detailed controls with generic switches.                                                                                                                                                                                                                                                  |
| Desk                | Optional notes. Appearance and connection topology/settings preview. Standalone hosted service independent of Rook being open; separate syncing desktop databases, not a shared desktop DB. Local PC copies work offline. Phone web access requires the hosted server/main PC to be running and reachable; independence from Rook does not imply independence from that machine’s power or connectivity. Notes enter agent context only by explicit attachment. |
| Advanced            | Existing execution/model tuning and fallback controls. Preserve v2 Trace sync and permission-example routes here. Group by existing field purpose; no speculative knobs.                                                                                                                                                                                                                                                                                        |

Page structure: title, one purpose line, section labels and plain form rows. Hairlines between groups, no cards. Labels above multiline editors. Two-column label/control rows only when space permits. Named states: loading, empty, applying, applied, failed. Field error stays adjacent; Retry preserves edits.

### Persistence

Actual application: preserve each existing setting’s scope and save behavior. Moving a control does not change application/workspace/account storage. Label scope per section. Proposed voice/appearance preferences are intended to persist if approved; this document does not define their backend.

Prototype: everything is in memory; no localStorage/database/network/credentials/microphone access. Say “Applied in preview”, not “Saved”. Scope labels describe intended application scope, not prototype storage. Preview scenarios belong in Preview guide, not ordinary settings categories. Voice options remain audit-dependent proposals.

## 3. Git — review first, commit deliberately

### Sidebar at 260px

12px horizontal padding. From top to bottom:

1. Branch selector + ellipsis menu, 32px row. Second line checkout/worktree target. Third line upstream/ahead-behind or unpublished state. Truncate long names visually but expose full names in accessible labels/tooltips and menu heading.
2. Changes / History, 36px; Fetch icon at trailing edge.
3. Changes context: “Working tree · HEAD” comparison selector; full-width Review changes; 32px file filter.
4. Flexible scrolling file list. Header checkbox + “2 of 3 included”. Each row: inclusion checkbox, filename, status letter; directory on second line when needed. 36px single-line / 52px two-line. Filename opens diff; checkbox only changes inclusion. Context menu holds secondary actions.
5. Compact sticky footer: “Commit 2 files…” 32px button; one contextual Publish branch / Sync changes with counts / Up to date row. Secondary “Update from main · N” only when relevant. On short windows remote actions move to branch menu, not offscreen. Never permanently expand a commit form above the files.

Checkbox means include in next commit, matching current source semantics, not already staged in Git. Preserve unchecked/checked/mixed partial selection. Do not invent Staged/Unstaged lists from v2 inclusion state. Review hunk inclusion and actual Git index state remain distinct. Filtering never silently changes hidden-file inclusion.

### Commit editor tab — mockup proposal, not production approval

Evaluate this relocation in the standalone mockup only. The owner has not approved moving production commit composition out of the sidebar; the destinations below describe the proposed prototype, not an instruction to change the application.

Commit N files opens an editor-area tab, not modal or sidebar dashboard; agent stays visible. Content max-width 720px, left aligned, padding 24px (16px under 480px editor width).

Order: Commit changes heading; branch/checkout target; selected-file summary + Review selected; Summary multiline field min-height 64px; Add description disclosure (open when populated); Suggest message; mode row; primary Commit N files + Cancel. Fields stack and page scrolls. Branch target remains visible and wraps rather than dangerous truncation. Sidebar remains the file selector.

Modes: Normal commit; Amend last commit; Commit on new branch. Amend shows target commit and existing-message semantics, preserving edited drafts. New branch reveals name + Suggest branch name. Mutually exclusive modes. Normal commit requires selection/message, with visible disabled reason. Preserve existing amend exception for message-only changes and empty message retaining the old message. Main comparison is review-only: “Compare with HEAD to commit” action retains draft.

Success: “Committed in preview”, next Publish/Sync action; never automatic push. Failure keeps draft/selection. Cancel retains draft for this prototype session. Undo local commit appears only when eligible and explains that files are retained.

### Control relocation inventory

| Capability                                | Destination                                                                                    |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Switch branch/default/previous            | Branch selector/menu: Switch to main; Switch back to …                                         |
| Worktree                                  | Second context line opens existing worktree control                                            |
| Base                                      | Visible Changes comparison selector, mirrored in review header                                 |
| Full review                               | Review changes opens existing editor review                                                    |
| PR open/create                            | Branch menu; existing PR also gets labeled context link when available                         |
| Filters/include all/per-file/partial      | File filter and checkboxes; preserve hunk-selection review controls                            |
| Diff/source/revert file                   | Filename opens diff; context menu Open source / Revert changes…; preserve editor diff controls |
| Revert all                                | Separated destructive branch-menu item; scope confirmation                                     |
| Summary/description/AI suggestion         | Commit tab                                                                                     |
| Amend/new branch/branch suggestion        | Commit mode menu and revealed fields                                                           |
| v2 commit-and-sync/publish                | Commit action menu with explicit combined-action confirmation; never default                   |
| Fetch/publish/sync                        | Fetch beside tabs; one contextual footer action; branch menu retains all                       |
| Update main                               | Update from main means merge main into current branch, not checkout; contextual footer/menu    |
| History/filter/commit detail              | History replaces files; commit opens detail editor; commit form absent                         |
| Undo eligible local commit                | Success and contextual History action                                                          |
| Comments/viewed/PR verdict/checks/threads | Existing full editor review, not sidebar                                                       |

Sync distinguishes push-only, pull-only, diverged and unknown tracking. Retain current diverged rebase-then-push-on-next-click behavior; do not falsely declare sync complete after rebase. Confirmation names branch/destination/action. Detached HEAD explains publish unavailability. Named states: no repo, loading, empty, no filter matches, busy, error, unpublished, ahead, behind, diverged, conflict. Only the running operation spins.

Merge conflict state overrides ordinary footer: amber “Merge in progress · 2 unresolved”; conflicted files first; Resolve conflicts opens editor. Preserve Accept current/incoming/both, save/staging behavior and residual-marker warning. Commit merge is disabled until existing requirements permit. Abort merge stays labeled and confirmed. Hide normal amend/new-branch/remote actions during merge without removing them globally.

## 4. Local voice draft design

Mic inline in composer tools immediately before send/action group. Silver resting; tooltip Dictate into draft. A status strip appears inside composer only during setup/listening/review/error. No recorder window, decorative waveform or transcript chat message while speaking.

Incoming words appear directly in the chatbox draft, not a separate preview or mandatory Insert step. On start, anchor a recognizer-owned segment at the caret; a selection is not replaced (insert after its end). Add spacing only as needed and track it as part of this voice session. Final recognized words use normal draft typography; the revisable partial tail remains inline, silver with a dotted underline. A Live label belongs in the composer status strip, not in the draft text.

Keep existing typed text editable and protected. Recognizer revisions may replace only its own temporary tail, never the surrounding draft or user edits. If the user edits inside that tail, finalize the visible segment and stop dictation before accepting the edit; late recognition updates cannot overwrite it. Stop finalizes words in place and leaves an ordinary editable, unsent draft. Optional Review simply focuses/selects the dictated passage for correction; it is not a gate before sending.

Cancel while active, or Undo dictation afterward, removes only text and added spacing owned by this voice session. Preserve pre-existing text and subsequent manual edits; never restore an old whole-draft snapshot. Treat user-edited portions as user-owned. Keep session-scoped undo available after Stop, with no confirmation for ordinary stop/cancel/undo.

| State             | Controls/behavior                                                                                                                                                                                                            |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Idle              | Mic and existing composer actions; no status strip                                                                                                                                                                           |
| Permission needed | Microphone access required; Allow microphone… / Cancel. Real OS request follows explicit action only. Prototype says Simulate permission and requests nothing.                                                               |
| Model missing     | No local transcription model connected; Open Voice settings / Preview simulation / Cancel. No cloud fallback.                                                                                                                |
| Starting          | Starting dictation — simulated; Cancel                                                                                                                                                                                       |
| Listening         | Mint mic, Listening — simulated; words arrive directly in draft, partial tail revises in place; Stop dictation / Cancel                                                                                                      |
| Stopping          | Finishing transcription — simulated; Cancel remains; finalize visible tail in place and ignore stale results after cancellation                                                                                              |
| Finalized         | Normal editable draft; Dictation stopped — simulated; Undo dictation / optional Review. Sending is available but never automatic. No Insert button.                                                                          |
| Optional review   | Focus dictated passage for ordinary editing; no confirmation or approval step; normal Send remains available                                                                                                                 |
| Error/denied      | Explanation; Retry / Voice settings. Existing typed text survives. If words already arrived, stop revisions and retain visible words in place with an Unverified transcription notice and Undo dictation; no insertion step. |

Disable send and submission shortcuts only during starting/listening/stopping with “Stop dictation before sending”. Stop immediately leads to the ordinary draft once finalization finishes; no mandatory review. Agent Stop remains functional. Leaving a session stops/finalizes dictation in that session’s draft without a confirmation tax; never transfer words into another session. Escape cancels active dictation only, preserving typed text. Announce state changes, not every partial character; respect reduced motion.

Simulation text: “Check the zero reading case before changing the calibration.” Demonstrate direct draft insertion and partial revisions deterministically, with no audio/permissions/download/model calls. Simulated remains visible. Audit update supplied by Claude: local rook-voice Whisper crate is used by the Rook assistant; coder integration is not yet confirmed. This is not evidence that a model is available in the mockup or that coder dictation is connected. Real integration, model setup, device location and audio/permission handling remain pending the audit.

## 5. Review gates for the mockup

- At 1280×800 and 1440×900, full-window shell retains bars/panes, resizers and every listed control; nothing below 13px.
- Settings starts General, retains vertical navigation at every size, maps all existing pages, preserves drafts and exposes failed-apply state honestly.
- Git at 260px prioritizes files. Exercise partial/empty selection, main comparison, amend, new branch, unpublished, divergence, failure and conflict. History remains separate.
- Voice demonstrates incoming words directly in draft, in-place partial revisions, Stop finalization, optional review, session-only undo/cancel, missing-model and permission-denied states using simulation only. Test typing before/during/after dictation and editing the temporary tail. No mandatory Insert/review step, no overwritten typed text, no late updates after stop/cancel and no auto-send.
- Check keyboard navigation, focus restoration, menu dismissal, accessible names, non-color status cues, contrast and reduced motion.
- Desk stays optional. No real Git, model, credentials, notes or backend connection claimed. Refresh resets prototype state.

## Owner decisions

Settings/Git/palette direction fits the owner’s feedback. The commit editor tab remains a proposal to evaluate in the mockup, not an owner-approved production relocation. Voice must transcribe live directly into the composer draft; the existing rook-voice Whisper finding informs the pending audit but does not establish coder integration. No additional backend decisions are needed to render this simulated visual prototype.
