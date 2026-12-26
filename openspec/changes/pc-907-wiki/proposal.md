# Proposal

## Why

The repository is public, and the manual explains each protocol in depth but not the whole: what the tool is, what it can and cannot do, what works with the equipment that somebody already has, and how it works inside. A stranger, or Germán in six months, has no place to start.

## What Changes

- New overview pages in `docs/guide/`, which also become part of the manual:
  - **Start:** what it is, and the first ten minutes.
  - **What can it do:** what it can do, what it cannot do and why, and what to buy.
  - **With what:** with nothing connected, with only a USB cable, and with each adapter.
  - **How it works:** the parts, the path of a write, the safety rules, and what is recorded.
  - **How do I:** recipes by goal, with pictures of Glossa.
  - **Help:** troubleshooting, questions, glossary, and what was tested and what was not.
- A generator that turns the manual into the pages of a GitHub wiki, with a sidebar, and `just wiki` to run it.
- Checks so that the new pages cannot contradict the program: bridges, features that are off, pictures and commands.
- The wiki of the repository, published by Germán, and links to it from `README.md`.

Out of scope: a website with GitHub Pages, a translation into Spanish, video, and any change to the programs.

## Capabilities

### New Capabilities

None. This is documentation and tooling: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `docs/guide/`, `docs/images/` and the generator. Changes `docs/SUMMARY.md`, `docs/check`, `justfile`, `README.md`, `CLAUDE.md` and `docs/roadmap.md`.
- The wiki is another Git repository, `Interpres-Glossa.wiki.git`. It is public, and only receives generated files.
- No new dependency for the programs.
- Depends on: pc-904
- PRD references: RNF-31, RNF-32, SEG-13
