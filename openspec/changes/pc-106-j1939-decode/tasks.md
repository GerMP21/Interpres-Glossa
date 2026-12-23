# Tasks

## 1. Decoder

- [ ] 1.1 Implement identifier and parameters; verify vectors for normal, unavailable and error values.
- [ ] 1.2 Implement passive reassembly and DM1; verify interleaved sources and missing packets.

## 2. Tables

- [ ] 2.1 Create the base table with sources; verify a test rejects entries without a source.
- [ ] 2.2 Implement user tables; verify invalid format and conflicts.

## 3. Client

- [ ] 3.1 Add `j1939 monitor`; verify live traffic from a fake source and a recording give the same result.
- [ ] 3.2 Write `docs/protocols/j1939.md` with table format and limits; verify its example loads.
