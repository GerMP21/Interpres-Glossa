# Design

## Context

The module on this PC has `gpio_mode_enforce`, off by default. With IIO active the pins are left to the ADC, so full CU-05 depends on their configuration.

## Goals / Non-Goals

**Goals:**

- Always show where a voltage comes from.

**Non-Goals:**

- Using the DAC and calibrating against an instrument.

## Decisions

### Read IIO through sysfs

These are single, slow readings, so IIO buffers are unnecessary.

### Leave `gpio_mode_enforce` off

It changes every pin. Document the `modprobe.d` file and decide after the hardware test.

## Risks / Trade-offs

- [Sysfs permissions do not follow `/dev` node rules] → Verify `interpres` can read the attributes without broadening write access.
- [The reference can vary with USB supply] → Report it as nominal until measured.

## Open Questions

- Can one pin be GPIO while another is ADC with the factory configuration? The `pc-016` bench answers this without changing the API.
