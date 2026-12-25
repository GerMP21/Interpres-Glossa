# Tasks

## 1. Rules

- [x] 1.1 Make `deny.toml` the only policy, without GPL or LGPL and with `sigrok`, `oxrok` and `j1939` rejected by name, and delete `deny-permissive.toml`; verify that `just deny` passes, and that it fails with `j1939` added for a moment (needs the network).
- [x] 1.2 Add `just separation` to `just check`; verify that it passes, and that it fails when a library depends on another crate of ours and when the search matches something that is linked.
- [x] 1.3 Replace the license rules of `CLAUDE.md` and `CONTRIBUTING.md`: nothing copied, translated or ported from a GPL or LGPL project, no such dependency, and sigrok only as another program; verify that no rule names the old split.

## 2. Origin

- [x] 2.1 Write `crates/SOURCES.md` with each module that uses data or formats of others, including `bridges.rs`, `capture.rs`, `btsnoop.rs` and `ble-capture`; verify each row against its document, and that what was read in kernel code says so.
- [x] 2.2 Confirm the USB identifiers of `bridges.rs` in the documents of each manufacturer; verify that the ones not found are marked as such.
- [ ] 2.3 Compare `capture.rs`, `btsnoop.rs`, `can.rs`, `flash.rs`, the logic decoders and the Bluetooth filter with sigrok, BlueZ, can-utils, flashrom and the kernel, in a separate session that Germán starts; verify that its conclusions are written down and that nothing copied remains.
- [x] 2.4 Run ScanCode locally, if Germán approves installing it; verify that every notice of others is explained.
- [x] 2.5 Germán confirms that no contract with a client or employer covers this code; verify that the answer and its date are in the ADR.

## 3. Licenses

- [x] 3.1 Change the SPDX headers, `REUSE.toml`, the `license` fields and `tests/data/network.txt`, and remove the texts that nobody uses; verify with `just reuse`, with `cargo metadata` that the eight crates say MIT OR Apache-2.0, and that `git status --short kernel/` is empty.
- [x] 3.2 Add `LICENSE-MIT`, with the name and year, and `LICENSE-APACHE`; verify that `just reuse` passes and that both are the official texts.

## 4. What people see

- [x] 4.1 Show one license in the settings and the About dialog of Glossa, in both languages; verify with a window test of each, and look at the new pictures of the settings.
- [x] 4.2 Rewrite the license section of `README.md`, with sigrok named as a separate program and the clause for contributions; verify its table against `REUSE.toml`.

## 5. Decisions and plans

- [x] 5.1 Write ADR 0012, mark 0011 as replaced and update their index; verify that it says what is given up.
- [x] 5.2 Update `CLAUDE.md` (layout, licensing, decisions, order of changes), `packaging/README.md` and `docs/roadmap.md` (this change, open decisions, questions for a lawyer); verify that `git grep -nE 'GPL-3|Gpl30|NotYetLicensed' -- ':!docs/adr' ':!openspec' ':!kernel' ':!deny.toml'` returns nothing.
- [x] 5.3 Correct the open plans that depend on the old license: `pc-306`, `pc-307`, `pc-904` and `pc-906`; add to `pc-901` and `op6-404` the license files, the notices of the dependencies and sigrok as an optional package, and the name of its firmware in Alpine to `op6-404`; add to `field-605` the decision about the history; verify each with `openspec validate --strict`.

## 6. Result

- [x] 6.1 Run `just check` and `just docker-test`; verify that the number of tests did not go down.
