# House rules (Zan's AGENTS.md rules)

Every writer reads this file. The repo's own `AGENTS.md` / `CLAUDE.md` also
applies: on conventions the repo wins; on safety the stricter rule wins.

## Code
- Smallest diff that solves it. Don't widen beyond the issue or plan
  section; anything new becomes a note or an issue the user approves.
- Match the surrounding code: naming, comment density, idiom, layout,
  error handling.
- File header: 1–2 lines on why the file exists. Above each block, a short
  "what" comment. A "why" comment only where code can't show it (vendor
  quirk, security rule, trap). Longer reasoning goes in the commit, the
  issue or `docs/trapstoknow.md`.
- No commented-out code, dead code or debug output.
- Shallow nesting, early returns. Extract named functions for complex
  conditions and long-function steps. One place for related checks. Never
  duplicate logic. Descriptive names (`role`, not `r`).
- Every behaviour change has a test that fails without it. Handle errors
  where they can be handled; no broad catch-alls. Run the repo's checks
  before calling anything done.

## Writing (issues, commits, PRs, comments)
- Assume a reader with no context. Why before what. Name files and define
  jargon. Say what breaks if skipped and what "done" looks like. Record
  rejected options. Full sentences.
- Every GitHub post ends with the Claude Code attribution footer.
- A document marked `status: active` is the source of truth; archived or
  superseded documents are history.

## Ask before proceeding (explicit yes from the user, every time)
- force-push or rewrite pushed history; delete branches or tags; commit to
  a protected branch; merge into the default branch; merge your own PR;
- `rm -rf` or bulk deletion; delete anything this session didn't create;
  drop or truncate tables; migrations against a non-local database; delete
  cloud resources;
- commit secrets or `.env`; add a dependency without checking maintenance
  and security; disable auth, CORS or security middleware; change
  permissions or IAM;
- change CI/CD, deploy scripts or infra-as-code; change staging/production
  env vars; deploy (test on localhost); major-version upgrade of a core
  dependency; reshuffle a lockfile;
- skip, delete or weaken tests, or disable linters/type-checkers, to get
  green or to get the council to pass;
- refactor across more than a handful of unrelated files; change a public
  API; rename or move files other tooling may reference.

If the work needs one of these, stop, say what and why, and wait. No "dry
run" that quietly does it.
