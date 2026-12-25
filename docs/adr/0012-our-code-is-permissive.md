# 0012. Our code is permissive

- Status: accepted; applied by `pc-217`
- Date: 2026-12-24
- Decided by: Germán
- Source: "Plan para pasar Interpres y Glossa a MIT"; replaces [0011](0011-the-tool-is-gpl-and-two-libraries-are-permissive.md)

## Context

With the mixed license, a manufacturer could use our decoders, but not integrate the daemon, the app, the reports or the scripts in a closed product. Germán is the only author and nothing was published, so the license can still change without asking anybody.

## Decision

| Part | License |
|---|---|
| Everything that we wrote: programs, libraries, tests, packaging and documentation | MIT OR Apache-2.0 |
| Code loaded into the kernel | GPL-2.0-only; new drivers of our own can be GPL-2.0-only OR MIT |
| Session format specification | CC-BY-4.0 |
| Sample captures and sessions | CC0-1.0 |

It is both licenses, and not only MIT, because Apache-2.0 also grants patents and MIT can be combined with the GPL-2.0 of the kernel. Contributions still use the DCO, without a CLA.

## Consequences

- Anybody can sell a closed version of the tool, also of the reports, scripts and session files that were kept under the GPL on 2026-12-23. The names are what identifies ours, so the trademark search matters more.
- Nothing from a GPL or LGPL project can enter our code. Checks reject such dependencies and any link to sigrok, which stays a separate program that runs through pipes. No tool detects copied code: [`crates/SOURCES.md`](../../crates/SOURCES.md) and the review before publishing do.
- Copies and commits from before `pc-217` stay under the GPL for whoever has them. Before opening the repository, Germán decides whether its history is published.
- No contract gives a client or an employer rights over this code. Germán confirmed it on 2026-12-25.
