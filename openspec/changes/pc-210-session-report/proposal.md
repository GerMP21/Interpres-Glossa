# Proposal

## Why

Germán's clients need a readable summary, not JSON. The report turns a session into a deliverable without adding conclusions the data does not support.

## What Changes

- Report generated from a session.
- Context fields entered by the technician.
- HTML output ready to print.
- Generation from the CLI and Glossa.

## Capabilities

### New Capabilities

- `session-report`: Produces a readable client report whose data can be traced back to the recorded session.

### Modified Capabilities

None.

## Impact

- Adds a report generator, a CLI command and an action in Glossa.
- Depends on: pc-209
- PRD references: SES-06, CU-10
