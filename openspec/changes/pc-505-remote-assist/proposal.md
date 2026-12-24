# Proposal

## Why

Guiding a technician remotely is Germán's second source of income. This connects his CLI and Glossa to the other device, completing CU-11.

## What Changes

- Pairing by code or QR.
- Remote viewing from CLI and Glossa.
- Clear indication of remote device and read-only state.
- Reconnection with losses shown.

## Capabilities

### New Capabilities

- `remote-assistance`: Lets an expert follow a technician's capture remotely while the technician keeps full control of the equipment.

### Modified Capabilities

None.

## Impact

- Extends `interpres-client`, CLI and Glossa. Every new dependency of the client must pass its permissive license policy.
- Depends on: pc-504, pc-207, pc-209
- PRD references: CU-11, CLI-05, screen 12
