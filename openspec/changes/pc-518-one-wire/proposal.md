# Proposal

## Why

The DS18B20 is one of the most common thermometers in machines, tanks and cold rooms, and it uses 1-Wire, which Interpres does not have. The Pico board does.

## What Changes

- Look for 1-Wire devices and show their numbers and families.
- Read the temperature of DS18B20 thermometers, with their CRC and their resolution.
- Both ask for permission, because in 1-Wire everything is a write: even reading a temperature sends commands.
- Each command is sent once. The thermometer driver of Linux repeats it up to five times by itself, so its files are not used.
- Values that a broken or just powered sensor gives are marked, never shown as good.

It does not change the resolution, the alarms or the memory of a device, does not measure without stopping, and does not read other families. It does not support thermometers without a supply wire (parasite power), because the board does not.

## Capabilities

### New Capabilities

- `one-wire`: finds 1-Wire devices and reads known thermometers through a bridge, with permission and without repeating anything.
- `glossa-one-wire`: shows those devices and their temperatures.

### Modified Capabilities

None.

## Impact

- A new protocol in the daemon, the API, the CLI, Glossa, the sessions and the reports, and a decoder in `interpres-decoders`.
- The daemon uses the 1-Wire interface of the kernel through netlink. It needs no new capability.
- `CLAUDE.md`, which has 1-Wire as "later", and `docs/adr` for the new kernel interface.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-010, pc-015, pc-210, pc-214, pc-515
- PRD references: 1-Wire, which the PRD leaves for later
