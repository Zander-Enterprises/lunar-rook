# ADR 0168: Local Rook in the project sidebar

## Context

The local Dory model has a companion program for hybrid search, code navigation
and bounded test-driven repairs. A model URL by itself would bypass those features.

## Decision

- The chess rook beside Inbox opens a local tool for the active saved Git folder.
  Existing chats, accounts and model defaults stay independent.
- Ask answers one question from retrieved sources. Search and Graph work without
  loading Dory. Graph expects an exact function name.
- Repair runs the selected Python unittest or Node tests and proposes a diff.
  The user reviews it before applying. A changed snapshot or a different project
  requires a fresh repair. Applied changes are unstaged.
- Use the helper installed by `./rook install-lunar` from the models-rook checkout.
  No project can select a program, model endpoint or arbitrary test command.
  There is no cloud fallback. Only local Linux host folders are supported.

## Limits

The first index can take minutes. Closing the dialog does not cancel a job.
One request can run at a time. Project tests run in the helper's restricted
environment, with no package installation. Generated code still requires review.

## Graph index

Graph lookups use the helper's own index, not the Graphify index of
[ADR 0160](0160-automatic-graph.md). The helper takes only a request and a
folder, so sharing the index would mean changing models-rook, which is out of
scope here. Rejected for now; revisit when the helper can read a graph file.
