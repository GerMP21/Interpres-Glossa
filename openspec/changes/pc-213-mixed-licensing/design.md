# Design

## Context

The audit of 2026-12-23 found no mention of sigrok or Wireshark in the decoders, and every dependency of both crates is already permissive. Germán is the only author, so he can change the license. `interpres-api/src/client.rs`, `error.rs`, `stream.rs` and `types.rs` use nothing else from the workspace.

## Goals / Non-Goals

**Goals:**

- Neither permissive crate depends on anything else in the workspace, not even on each other.
- No change of behavior: the existing tests pass with only their imports changed.

**Non-Goals:**

- Publishing the crates (`pc-906`) or offering a commercial license.
- Relicensing copies already received by somebody under the GPL.

## Decisions

### Where each module goes

| Crate | License | Content |
|---|---|---|
| `interpres-decoders` | MIT OR Apache-2.0 | `can`, `j1939`, `isobus`, `modbus`, `speed`, `profiles` |
| `interpres-client` | MIT OR Apache-2.0 | `client`, `error`, `stream`, `types`, names and API version |
| `interpres-common` | GPL-3.0-or-later | `syntax`, `commands`, `script`, `run`, `chip`, `command`, `session`, `package`, `report` |

### A sixth crate, which the PRD does not list

The PRD names five crates and does not say where reports, scripts and session files go. In the client they would let anybody close the report generator, and in the daemon the clients could not use them. Default proposed to Germán, not confirmed.

### Decoders come only from specifications

`crates/interpres-decoders/SOURCES.md` names the document behind each decoder. Code from sigrok or Wireshark is never translated, not even in part.

### The test helper `misread` moves into the decoder's own tests

Otherwise a permissive crate would need the GPL crate `interpres-testing`.

### Names in English

The PRD writes `docs/formato-sesion/` and `tests/datos/`. The repository uses `docs/session-format/` and `tests/data/`, because all project writing is in English.

## Risks / Trade-offs

- [GPL code enters a permissive crate in a contribution] → The separate policy covers dependencies; the contribution guide and `SOURCES.md` cover copied code, which no tool detects.
- [J1939 or ISOBUS documents limit publishing a decoder] → It is a question for the lawyer, and it blocks `pc-906`, not this change.
