# Proposal

## Why

LoRa sensors reach kilometers, but an RTL-SDR only sees that they transmit. A Heltec WiFi LoRa 32 V3 with the Meshtastic firmware, which Germán chose on 2026-12-26, receives what other Meshtastic nodes measure and gives it over USB.

## What Changes

- Receive the telemetry of Meshtastic nodes through a board connected by USB: temperature, humidity, pressure, voltage, current and battery.
- Show each node with its values, the time since the last message, and the signal of the last hop.
- **Save only the nodes that the user chooses**, and never messages, positions or keys.
- Show the firmware, the region and the frequency of the board, and warn if the board can transmit by itself.
- Never ask the board to send anything by radio, nor change its settings.
- Commands `lora show` and `lora sensors`, and a screen in Glossa.
- A flag, `lora_sensors`, off by default.
- **A new program under GPL-3.0**, apart, because the definition of the messages of Meshtastic is GPL-3.0.

It does not install the firmware, receive LoRaWAN or other LoRa sensors, send messages, show maps or work as a gateway.

## Capabilities

### New Capabilities

- `lora-sensors`: Receives what Meshtastic nodes measure through a board connected by USB, without sending by radio and saving only the chosen nodes.
- `glossa-lora-sensors`: Shows the nodes, what they measure and what the board does by itself.

### Modified Capabilities

None. The board appears as the serial port that it is, and the rules of `device-access-policy` do not change.

## Impact

- Adds `helpers/lora-reader`, GPL-3.0-only, with its own package and its own `Cargo.lock`. It is outside the workspace, and nothing is linked to it.
- **It adds a row to the table of licenses that Germán decided on 2026-12-24, so it needs their confirmation before the first line of code.**
- Adds a flag, a D-Bus interface, a kind of live data and a file of the session.
- Changes the packages, `reuse`, `just deny`, `just separation`, the manual and the wiki.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-102, pc-203, pc-210, pc-214, pc-509
- Hardware: two Heltec WiFi LoRa 32 V3 for 915 MHz with antennas, and a BME280
- PRD references: none; it follows SEG-02
