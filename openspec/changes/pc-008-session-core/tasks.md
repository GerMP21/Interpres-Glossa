# Tasks

## 1. Format

- [ ] 1.1 Define versioned schemas; verify with reference examples and a file from a future version.
- [ ] 1.2 Document the format in `docs/sessions.md`; verify its examples with the same tests.

## 2. Recording

- [ ] 2.1 Implement automatic and manual sessions; verify both with the simulated bus.
- [ ] 2.2 Implement two-phase records, batching and loss entries; verify the order intent, operation, result.

## 3. Failures

- [ ] 3.1 Kill the daemon while it writes; verify recovery over one hundred repetitions.
- [ ] 3.2 Fill a tmpfs in the VM; verify no write reaches the simulated bus.
