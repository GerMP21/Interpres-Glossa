# Proposal

## Why

A signal that repeats can test a servo, dim an LED or check the driver of a motor without other equipment. The Pico board makes three of them, and since Linux 6.17 the kernel turns them off when the program that asked for them ends.

## What Changes

- Turn on a PWM signal in one of the channels of the bridge, with its period and its pulse, and change it or turn it off.
- Permission and a declared voltage, as with any output, since it can move real things.
- The real period and pulse are shown before confirming, because the board rounds them.
- The signal stops when its client releases the bus, leaves or fails, and when the service stops.
- It is only offered if the kernel gives the node that makes that possible.
- A warning that the signal **goes on while the computer sleeps**.

It does not make signals for motors with several phases, does not change the polarity, and does not measure.

## Capabilities

### New Capabilities

- `pwm-output`: makes repeating signals in the channels of a bridge, with permission and only while somebody is responsible for them.
- `glossa-pwm`: controls them, with a visible notice while any is on.

### Modified Capabilities

None.

## Impact

- A new protocol in the daemon, the API, the udev rules, the CLI, Glossa, the sessions and the reports.
- Needs Linux 6.17 or newer, and the module `pico-io` with waveforms, merged on 2026-12-28.
- `docs/safety.md`.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-010, pc-012, pc-205, pc-214, pc-515
- PRD references: none; its outputs follow the rules of RF-12
