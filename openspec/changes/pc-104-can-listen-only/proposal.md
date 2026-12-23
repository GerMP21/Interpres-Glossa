# Proposal

## Why

Listening to a machine is safe only if the adapter does not even acknowledge frames. This must be guaranteed before showing the first CAN frame.

## What Changes

- `can_listen` flag, off by default.
- CAN configuration in the controller's listen-only mode.
- Refusal of adapters that do not announce that mode.
- Receive-only code, with no transmit path.
- `can monitor` command.

## Capabilities

### New Capabilities

- `can-listening`: Receives traffic from a CAN bus without altering it, combining the controller's listen-only mode with software that cannot transmit.

### Modified Capabilities

None.

## Impact

- Adds the SocketCAN engine and `CAP_NET_ADMIN` to the systemd unit.
- Depends on: pc-101
- PRD references: RF-17, SEG-03, SEG-10, SEG-11, SEG-13, PRU-20, PRU-21, PRU-22
