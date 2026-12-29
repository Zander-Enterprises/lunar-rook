# ADR 0166 — Canopy and local permissions

Superseded by [ADR 0171](0171-canopy-answers-every-request.md).

## Context

The floating chat from [ADR 0165](0165-rook-assistant.md) can steer several sessions. The owner needs to move it and review requests without leaving the current task.

## Decision

Canopy is the popup. Rook is the assistant. The left grip and orbit form a single drag target spanning the height of the input bar. Show pending permissions from live sessions on this PC, including background workers. Show the workspace, session and requested action together. Keep the draft intact during review.

Only the owner can choose **Allow once** or **Deny**. Bind each answer to the workspace, session and pending request. The first answer wins across the IDE and Canopy. Keep the permission channel local to the OS user and separate from model messages and SSH.

## Rejected alternatives

Saved history cannot establish whether a request is still live. Voice commands and natural-language replies can be ambiguous. Session-wide grants and persistent cloud consent stay in the IDE. A permission must support a one-time answer to appear in Canopy.
