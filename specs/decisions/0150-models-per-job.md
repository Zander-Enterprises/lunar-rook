# ADR 0150: The user chooses models for each kind of work

Builds on [ADR 0139](0139-one-model-list.md), the one list of models to choose from.

## Context

There was one model for everything an agent hands off ("Sub-agents" under Advanced). But models are good at different things. The owner wants 3D, images and visuals to go to ChatGPT's Astra, coding to Claude Sonnet or Opus, and Claude as the manager that hands the work out. They also want several models for a job, with one preferred.

They added on 2026-12-28: "if I ask for a model make a model, don't make it more complicated". So this only chooses who does the work. It adds no steps, and no new way of making pictures or models.

## Decision

- **A Jobs page in the model settings.** _Manager_ is the model new chats start with, the same setting as the default under Models. Below it are _Coding_, _Research_, _3D modeling_, _Images_ and _Visuals_, each with an ordered list. The first is the preferred one.
- **`task` and `spawn_worker` take a `job`.** The agent names the kind of work, and `CoderModels::model_for_job` picks the first model on the list whose account can answer. Without a job, or with nothing chosen for it, the choice is as it was: for a sub-agent the sub-agent model, then the chat's own; for a worker the one new chats start with. A model the user asked for by name (`model` on `spawn_worker`, [ADR 0149](0149-sessions-from-any-chat.md)) comes before the job's.
- **Claude's versions can be chosen one by one.** Claude Code has no list to ask for, so the app names them: Fable, Opus, Sonnet and Haiku follow the newest version, and single versions such as Opus 5.6 can be added under Models. ChatGPT and the other accounts list theirs already.

## Limits

- **A Claude plan runs whole chats, not `task` sub-agents.** For `task`, Claude models are skipped and the next one on the list is used. They do work handed to a worker.
- **"Can answer" means signed in.** A model that is over its limit or fails is not replaced by the next one.
- **A sub-agent the user continues later** goes on with the sub-agent model, not the job's.
- **The agent decides which job a task is.** If it names none, the lists are not used.
- **The Claude versions are written into the app** and need an update for each new one. Any full name can be typed under Models if the account lists none.

## Rejected alternatives

- **Guess the job from the task's text.** A wrong guess sends work to the wrong account, and nobody sees why.
- **A free list of jobs the user names.** More to set up, and agents would have to learn each person's words.
- **An image tool.** It would be a new feature with its own cost. Not asked for.
