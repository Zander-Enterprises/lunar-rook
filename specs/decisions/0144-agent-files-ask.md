# ADR 0144: A write to an agent's instruction or settings file asks instead of being refused

Changes one point of [ADR 0143](0143-writes-ask-outside-the-project.md), which kept Rook's refusal.

## Context

Rook refused every write to a file agents take their instructions from (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.cursorrules` and the like) and to agents' settings (`.claude`, `.codex`, `.opencode`, `.agents`, `.mcp.json`, `opencode.json`). The reason holds: an agent that can rewrite its own instructions or settings unasked can remove its own limits, or leave instructions for the next agent.

In an IDE that refusal gets in the way of ordinary work. "Update AGENTS.md with what we just decided" is a normal thing to ask, and the owner would have had to make every such change by hand.

The owner decided on 2026-12-28: these writes ask instead.

## Decision

`moon-gate`'s `Policy` gets a switch, `asking_about_agent_files()`. It is off by default, so the policy as it came from Rook, and Rook's tests of it, are unchanged. Coder turns it on.

With the switch on:

- A write to an instruction file or to an agent's settings is not refused for being one. The judged call is marked as an agent file instead (`Approval::agent_file`).
- `judge_write_in_project` then answers `ProjectWrite::Ask` instead of giving the pass, so the owner is asked even inside the project. `judge_write_outside` asks as it did, and says the reason is the agent file (`WhyAsked::AgentFile`).
- The card says so: "Let the agent change this file? Agents take their instructions or settings from it.", with the whole path.

Two rules refused these files, and both had to change. `changes.rs` refused instruction files by name. Agents' settings were refused twice: by `EngineSettings::refuse_write`, and by the rule for names that may hold a sign-in, whose table includes the settings names (`.claude` and `.codex` through the home-only list as well). With the switch on, that table is built without the settings names (`needs_card_by_name_besides_settings`).

**What the switch does not lift.** Everything else is refused as before, in such a file's folder too: `.env` files and other names that may hold a sign-in (`.claude/.env`), copies of sign-in files (`.claude/.credentials.json`), private places in the home folder (`~/.claude` there is a sign-in folder, refused by the deny list), the Git side, login files, and a path that goes through a link.

## What is not done

- **`.cursor/rules` is still refused.** `.cursor` is on the home-only list of names that may hold a sign-in, and it is not one of the settings names the switch leaves out.
- **`.husky` and Git hooks are still refused.** They are the Git side, not agent files; the owner was not asked about them.
- **A yes is for one write.** Every change to `AGENTS.md` asks again.
- **The card does not show what would change**, only the path. For an instruction file the content is the point, so a diff on the card is the obvious next step.
- **Not tested in a running app.**

## Rejected alternatives

- **Keep refusing.** Safer, and what Rook did, but the owner edits those files by hand then.
- **Let them through inside the project like any other file.** The reason for the rule holds; asking keeps the owner in the decision.
- **Remove the rules from the gate.** The switch keeps Rook's behaviour and its tests intact, so the two can be compared and Rook's can still be chosen.
