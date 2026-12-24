# Tasks

## 1. Detection

- [ ] 1.1 Verify how this kernel announces overcurrent, from its documentation and without causing it; record the result in the design.
- [ ] 1.2 Read the counters and their changes; verify with a sample sysfs tree: one port, shared report, earlier count and removed hub.

## 2. Clients

- [ ] 2.1 Show the warning in Glossa and the CLI, and record it; verify with a fake daemon and in both languages.
- [ ] 2.2 Document power, hubs and the limits of the warning in `docs/bridges.md`; verify that each action is possible.
- [ ] 2.3 Repeat with a current-limited hub on the bench, only if Germán has one made for this; otherwise leave the task open.
