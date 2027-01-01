# ADR 0192: Settings is a list of sections, basic first

## Context

Settings opened on Models, and switching pages threw away unsaved input.

## Decision

- A permanent left list: General, Appearance & editor; Models, Jobs,
  Accounts; Instructions, Memory, Skills, Tools, Advanced.
- General links to where each basic is really set; it stores nothing.
- The gear and palette open General. Links that are about models still open
  Models, and account links open Accounts.
- Visited pages stay mounted. Closing with unsaved input asks first.

## Rejected

- Voice and Desk sections: there is nothing to set yet.
- Top tabs, which run out of room.
