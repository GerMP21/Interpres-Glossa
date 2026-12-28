# Proposal

## Why

The Pico board also has a logic analyzer of 16 channels and up to 100 MHz, faster than the FX2, that works while its other buses do. It can also start with a trigger, which Interpres does not have yet.

## What Changes

- The analyzer of the board appears as a logic bus, with its channels, rates and longest capture.
- Captures in `.sr` as today, with the same decoding and the same view.
- **Triggers:** wait until some channels have some levels, with a part of the capture from before.
- A time limit in every capture, since the board says nothing when it fails.
- A trigger that never comes is told apart from a capture that failed, as far as it is possible.

It does not add edge triggers, which the board does not have, nor triggers in the FX2.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `logic-capture`: another analyzer, triggers and time limits. This capability comes from `pc-306`, which is not archived yet.

## Impact

- The capture service, the discovery, the CLI and Glossa's capture form.
- `sigrok-cli` is still a separate program. The driver is `ols` instead of `fx2lafw`.
- The capture request of the API gets optional fields.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-306, pc-307, pc-309, pc-515
- PRD references: M3, logic analyzer; it extends `pc-306`
