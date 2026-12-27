# Proposal

## Why

The radio spectrum shows that something transmits at 433 or 915 MHz, but not what it says. With the same RTL-SDR receiver, a technician could check whether a weather station, a thermometer or a tire sensor is alive and what it measures.

## What Changes

- Decode the sensors that `rtl_433` knows, with that program running apart, as `rtl_power` does.
- Show live which sensors are heard: model, identifier, channel, values with their unit, battery, relative level and time since the last message.
- **Save only the sensors that the user chooses.** The rest, which can belong to neighbors, is shown and forgotten.
- Say of a remote control only that one was heard, without its code. Do the same with car keys, alarms and gates.
- Say which integrity check each message passed, and mark those that have none.
- Commands `radio sensors`, and a screen in Glossa on the page of the receiver.
- A flag, `radio_sensors`, off by default.

It does not transmit, repeat codes, decode unknown signals, receive two bands at the same time or share the receiver with the spectrum. LoRa is `pc-513`.

## Capabilities

### New Capabilities

- `radio-sensors`: Receives what known radio sensors measure, saves only the chosen ones and never claims more than the message proves.
- `glossa-radio-sensors`: Shows the sensors that are heard and lets the user choose which to save.

### Modified Capabilities

None. `radio-spectrum` keeps its rules; both use the same receiver, one at a time.

## Impact

- Adds `rtl_433` (GPL-2.0) as an optional dependency that runs as a separate program. Nothing is linked to it nor copied from it.
- Adds a flag, methods in the D-Bus interface of the radio, a kind of live data and a file of the session.
- A decision record: a second program for the exception of ADR 0013.
- Changes the packages, the manual and the wiki, including the page of what the tool cannot do.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-508
- PRD references: none; it follows SEG-02
