# ADR 0204: What Rook trashes is deleted after 7 days

Builds on [ADR 0200](0200-pull-request-clean-up.md) and [ADR 0203](0203-closed-work-folders-go-to-the-trash.md). Issues #145 and #139.

## Context

Rook moves finished and closed work folders to the system's trash, and saves
commits no branch holds as references under `refs/rook/kept/`. Neither ever went
away. A work folder is often 500 MB. The owner decided on 2027-01-01 that both
are kept for 7 days.

## Decision

- **Rook notes each work folder it trashes:** its full path and the seconds
  between which it was moved, one file each in `trashed-folders` beside the
  chats. Files the owner trashes in the file tree are not noted.
- **At start-up and then once a day** it deletes the noted folders older than 7
  days from the trash. Only the one item with the same path and a time in the
  note's range counts as that folder; the rest of the trash is the owner's.
- **Two looks must agree.** Something goes only when a look at least 12 hours
  earlier already found it older than 7 days. A PC that starts with a wrong clock
  would otherwise delete young work at once.
- **Any doubt deletes nothing:** an unreadable trash, two matches, an item
  without a time, or a mount inside the folder, whose files would go too. The
  trash is read again right before each deletion, since the owner may be using it.
- **A folder that is not found in the trash** was probably restored. Its note is
  kept 30 more days, as the trash can also be unreadable for a while.
- **Saved commits carry their time in the name**,
  `refs/rook/kept/<unix seconds>/<label>/<commit>`, and that same look drops them
  after 7 days. A commit that is saved again gets 7 days of its own. Git removes
  the commits themselves some time after that.

## Rejected alternatives

- **Emptying everything in the trash that came from a `.worktrees/` folder:** the
  owner may have put it there.
- **A trash of Rook's own:** the owner could not restore from the file manager.
- **The time from git's history of the reference:** git keeps none for these.

## Limits

- macOS gives no list of its trash, so folders stay there until it is emptied.
- Linux notes the time of an item without its time zone. After a change of zone,
  or in the hour the clocks go back, a folder no longer matches its note and stays.
- A folder trashed while the clock is days behind can go soon after it is set right.
- A clock that is a week ahead at two starts in a row, 12 hours apart and with no
  look in between, still deletes young work.
- A damaged info file in the trash can stop every look at it; the log says so.
- Saved commits go only in projects that are open in Rook at that look.
- A folder whose trash is on a drive that stays away for more than 30 days after
  it was due is forgotten and stays there.
- A folder whose note could not be written stays in the trash; the log says so.
