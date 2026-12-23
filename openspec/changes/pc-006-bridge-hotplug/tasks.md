# Tasks

## 1. Detection

- [ ] 1.1 Implement listening and enumeration; verify in the VM with a `dummy_hcd` ACM port connected and disconnected twenty times.
- [ ] 1.2 Group nodes per bridge; verify with sysfs trees that deliver nodes in different orders.

## 2. Contract

- [ ] 2.1 Add the limits table with source and `unmeasured` state; verify every MVP bridge with a test.
- [ ] 2.2 Emit signals and add `bridges` and `watch`; verify with two simultaneous clients.
- [ ] 2.3 Document bridges and limits in `docs/bridges.md`; verify its table matches the code.
