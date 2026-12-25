# Proposal

## Why

Germán decided on 2026-12-24 that everything written for this project becomes permissive, so that a manufacturer can integrate all of it and not only the two libraries. It is cheapest now: he is the only author, nothing was published and no work is half done. The first outside contribution or published version would make it harder.

## What Changes

- **BREAKING** for whoever relied on copyleft: Interpres, Glossa, the CLI, their shared crates, the tests, `packaging/` and the documentation go from GPL-3.0-or-later, or from no license, to MIT OR Apache-2.0.
- One license policy for every dependency, without GPL, LGPL or AGPL, and with `sigrok`, `oxrok` and `j1939` rejected by name.
- A check that sigrok stays a separate program and that the two libraries depend on nothing else of the project.
- A record of where the data and formats that we did not invent come from, `crates/SOURCES.md`.
- The license that Glossa shows, the README, the contribution rules, a new decision record and the open plans that name the old license.

These keep their license: `kernel/` (GPL-2.0-only), `docs/session-format/` (CC-BY-4.0) and `tests/data/` (CC0-1.0, where one file said GPL by mistake).

Out of scope: package recipes (`pc-901`, `op6-404`), the name of sigrok's firmware package in Alpine (`op6-404`), the Spanish PDFs, publishing anything, and rewriting the history of the repository.

## Capabilities

### New Capabilities

- `software-licensing`: States under which license each part is received, and keeps the permissive parts free of copyleft code and separate from the GPL programs that they use.

### Modified Capabilities

None. Glossa's settings are specified in `pc-215`, which does not name a license.

## Impact

- 280 SPDX headers, `REUSE.toml`, `Cargo.toml`, `LICENSES/`, `deny.toml`, `justfile`, two texts of Glossa and its pictures of the settings. No behavior of the daemon, the API, the CLI or the session files changes.
- Lets go of what the GPL gave: anybody may sell a closed version, also of the reports, scripts and session files that Germán had kept under the GPL on 2026-12-23. Copies received before stay under the GPL.
- Replaces ADR 0011.
- Depends on: pc-213, pc-215, pc-507
- PRD references: Licenses, Repository; RNF-23, RNF-30
