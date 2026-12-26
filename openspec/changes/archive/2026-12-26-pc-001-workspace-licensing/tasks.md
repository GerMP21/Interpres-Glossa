# Tasks

## 1. Repository

- [x] 1.1 Initialize git with a Rust `.gitignore`; verify `git status` does not list `target/`.
- [x] 1.2 Create the workspace with five crates; verify `cargo build` finishes without compiling GTK.
- [x] 1.3 Create `kernel/`, `packaging/`, `tests/` and `docs/adr/`, each with a README; verify the root README has the license table.

## 2. Licensing

- [x] 2.1 Add `LICENSES/`, per-directory `COPYING`, `REUSE.toml` and SPDX headers; verify with `reuse lint`.
- [x] 2.2 Configure `cargo deny`; verify it rejects a GPL-3.0-only dependency added temporarily for the test.

## 3. Single check

- [x] 3.1 Create `just check` with fmt, warning-free clippy, tests, reuse, deny and audit; verify it fails when any one of them fails.
- [x] 3.2 Record the December 22 and 23 decisions in `docs/adr/`; verify each ADR cites its PRD source.
