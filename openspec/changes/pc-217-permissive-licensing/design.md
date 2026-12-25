# Design

## Context

Germán's plan of 2026-12-24 was written over commit `26839ac`. On the same day its commands were rehearsed over `470ef96`, in a copy that was then deleted: 280 headers changed, `reuse lint` passed with 888 of 888 files, nothing changed in `kernel/`, and the strict policy accepted the 261 external packages. Neither rehearsal compiled the result. Every commit is by Germán.

Text that no tool sees also names the old license: `README.md`, `CLAUDE.md`, `CONTRIBUTING.md`, `docs/roadmap.md`, `settings.rs`, `window.rs` and several open plans.

## Goals / Non-Goals

**Goals:**

- One rule for all our code, so that a file can move between crates.
- What protected us through the GPL by accident stays protected by an explicit check.

**Non-Goals:**

- Deciding legal questions. They stay in the list for a lawyer.
- Rewriting the CH347 driver.

## Decisions

### MIT OR Apache-2.0 instead of MIT alone

Whoever receives the code chooses. MIT keeps it compatible with GPL-2.0-only, and Apache-2.0 adds a patent grant. The two libraries already use it and it is the custom in Rust. MIT alone has a shorter text, but would change the libraries too. Confirmed by Germán on 2026-12-24.

### Rules and headers in the same change

The plan separates them so that headers could wait, with a temporary exception in `deny.toml` for our own GPL crates. Nothing else is in progress now, so both go together and the exception is not needed. The rules are done first.

### The documentation has the same license

Its license was undecided. It takes the one of the code, except the session format. This closes task 2.3 of `pc-904`.

### An explicit check for the independence of the libraries

`deny-permissive.toml` rejected GPL dependencies in the two libraries, and so also our own GPL crates. With everything permissive, the file has no use and that protection would disappear in silence. `just separation` looks at `cargo tree` for both and fails if another crate of the workspace appears.

### `just separation` uses the build that already exists, and is not called `isolation`

`tests/docker/check-isolation` already exists for something else. The plan compiles a release version for `ldd`, which is heavy for this computer. What is linked does not depend on the profile, so the recipe looks at the development build, after the tests. It also looks for sigrok in the complete list of dependencies. A recipe line that starts with `!` fails when the command finds something.

### The origin is recorded as it was

The plan proposes to confirm the limits of `bridges.rs` in datasheets and to change the comments that cite the kernel drivers. Identifiers can be confirmed there. Many limits cannot, because they describe the driver: the longest message that it accepts, or that it cuts longer ones in silence. The API also tells the user that these come from the driver. So the comments stay, and `crates/SOURCES.md` says which driver and which facts. The Bluetooth capture is included: it follows the Bluetooth specification, `btsnoop(7)` and `hci(7)`, and `net/bluetooth/hci_sock.c` was read while designing it.

### Comparison with GPL projects in a separate session

Comparing needs somebody who reads GPL code, and whoever writes decoders must not. It is done in another folder and in a session that writes no code here, and only its conclusions reach the repository. If something was copied, it is deleted and written again from its specification by somebody who did not see the original.

### `License::Custom` in the About dialog

GTK has no value for two licenses. `Custom` with the text of the choice says it exactly, while `MitX11` would leave out half.

### Completed changes are not rewritten

`pc-213` and ADR 0003 and 0011 stay as history. Only open plans and current documents are corrected.

## Risks / Trade-offs

- [Somebody sells a closed copy] → Accepted by Germán. The names are what tells ours apart, so the trademark search matters more.
- [Something was copied from a GPL project without a notice] → Comparison and ScanCode before anything is published. The headers do not wait, because the repository is private.
- [A contract gives a client or an employer rights over this code] → Only Germán can know. He confirms it before anything is published.
- [Old commits still say GPL] → Whoever has them can use them that way. Decide before opening the repository whether its history is published.
- [A search and replace changes text that it should not] → Only complete SPDX lines are replaced, and `kernel/` is excluded and verified.

## Migration Plan

Everything goes in one signed commit, so that the date of the change is clear. Until something is published, reverting that commit undoes it.

## Result of ScanCode

Run on this computer on 2026-12-25 over the 428 files of the repository, without `openspec/`, pictures, `Cargo.lock` and the texts in `LICENSES/`.

- **Copyright of others:** only Alexey Starikovskiy, in the driver under `kernel/ch347/src`, and the Free Software Foundation, in the text of the GPL. Both are under `kernel/`, apart from the line of `REUSE.toml` that names the first one.
- **Files under the GPL:** only under `kernel/`.
- **Mentions of other licenses outside `kernel/`:** documents that explain the licenses (`README.md`, `CLAUDE.md`, `CONTRIBUTING.md`, `docs/`, `SOURCES.md`), the lists of `deny.toml`, `REUSE.toml` and the package recipe, a text of the settings screen about sigrok and its test, and the tests and scripts that check all this. None is a notice about copied code.
- The scanner compares licenses and notices, not code. The comparison of code is task 2.3.
