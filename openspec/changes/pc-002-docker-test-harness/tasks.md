# Tasks

## 1. Container

- [x] 1.1 Create the test image; verify it has Rust, D-Bus, polkit and socat, and builds from a pinned digest.
- [x] 1.2 Create `just docker-test` with a time limit; verify that success, a failing test and a hang return the right code and leave no container running.
- [x] 1.3 Verify from inside that the project is read-only, there is no network, no hardware node is present and no capability is held.
- [x] 1.4 Verify that `lsmod` on the PC is the same before and after.
- [x] 1.5 Document use and limits in `tests/docker/README.md`; verify its commands.

## 2. CI

- [x] 2.1 Write the CI workflow calling `just check` and `just docker-test`; verify its syntax with `actionlint` and note that the first real run happens when Germán pushes.
