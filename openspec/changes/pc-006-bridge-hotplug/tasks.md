# Tasks

## 1. Detection

- [x] 1.1 Implement listening and enumeration; verify in Docker with a fake device source that connects and disconnects a bridge twenty times; the kernel check is in `pc-900`.
- [x] 1.2 Group nodes per bridge; verify with sysfs trees that deliver nodes in different orders.

## 2. Contract

- [x] 2.1 Add the limits table with source and `unmeasured` state; verify every MVP bridge with a test.
- [x] 2.2 Emit signals and add `bridges` and `watch`; verify with two simultaneous clients.
- [x] 2.3 Document bridges and limits in `docs/bridges.md`; verify its table matches the code.
