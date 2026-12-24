# Tasks

## 1. Split

- [ ] 1.1 Create `interpres-common` and move its modules; verify that `cargo tree` shows no workspace dependency in the other two crates.
- [ ] 1.2 Rename both crates and update imports, `CLAUDE.md` and `docs/`; verify that no old name remains outside completed changes.
- [ ] 1.3 Move `misread` into the decoder's tests; verify that the crate has no workspace dependency, including for tests.

## 2. Licenses

- [ ] 2.1 Add the MIT, Apache-2.0, CC-BY-4.0 and CC0-1.0 texts, and the SPDX header and `license` field of both crates; verify with `reuse lint`.
- [ ] 2.2 Move sample traffic to `tests/data/` under CC0-1.0; verify that the tests and the bench guide use the new path.
- [ ] 2.3 Add the policy for the permissive crates to `just deny`; verify that a temporary GPL-3.0-or-later dependency is rejected in each one and accepted in the daemon.
- [ ] 2.4 Update the README with the PRD's paragraph and a table per directory; verify it against `REUSE.toml`.

## 3. Contributions

- [ ] 3.1 Write `SOURCES.md` with the document behind each decoder; verify that every module is listed and has no unknown source.
- [ ] 3.2 Write `CONTRIBUTING.md` with the DCO, the rule about sigrok and Wireshark, and no CLA; verify that CI rejects a pull request commit without `Signed-off-by`.

## 4. Result

- [ ] 4.1 Run `just check` and `just docker-test`; verify that the number of tests did not go down.
