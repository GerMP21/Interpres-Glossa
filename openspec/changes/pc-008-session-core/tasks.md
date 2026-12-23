# Tasks

## 1. Format

- [x] 1.1 Define versioned schemas; verify with reference examples and a file from a future version.
- [x] 1.2 Document the format in `docs/sessions.md`; verify its examples with the same tests.

## 2. Recording

- [x] 2.1 Implement automatic and manual sessions; verify both with the simulated bus.
- [x] 2.2 Implement two-phase records, batching and loss entries; verify the order intent, operation, result.

## 3. Failures

- [x] 3.1 Kill the daemon while it writes; verify recovery over one hundred repetitions.
- [x] 3.2 Fill a tmpfs in Docker; verify no write reaches the simulated bus.
