# Tasks

## 1. Format

- [ ] 1.1 Write the new metadata; verify with one and several bridges, a crash and a full disk.
- [ ] 1.2 Read both versions; verify that a session of format 1 keeps its hash after being opened, searched and exported.
- [ ] 1.3 Show the new data in Glossa, the CLI and the report; verify the texts in both languages.

## 2. Specification

- [ ] 2.1 Write `docs/session-format/` with its license; verify by test that it defines every field that the program writes.
- [ ] 2.2 Add complete, interrupted, damaged, lossy and format 1 samples to `tests/data/`; verify that they contain no real personal data.
- [ ] 2.3 Read the samples with a short script written only from the specification; verify that it finds the same operations and losses.
