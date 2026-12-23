# Proposal

## Why

Switching a relay and measuring a battery should take a tap, without risking an accidental output. This completes CU-05 in Glossa.

## What Changes

- Line view with function, direction and level.
- Outputs with confirmation and visible active state.
- ADC readings with reference and warnings.
- Live edges.

## Capabilities

### New Capabilities

- `glossa-gpio-adc`: Controls GPIO lines and shows analog measurements while keeping active outputs and measurement limits visible.

### Modified Capabilities

None.

## Impact

- Adds the GPIO and ADC screen.
- Depends on: pc-012, pc-013, pc-204
- PRD references: CU-05, RF-13, RF-14, GUI-03
