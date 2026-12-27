# Proposal

## Why

Industrial sensors of pressure, level and flow speak with a current of 4 to 20 mA. With a resistor and an analog input that Interpres already reads, a technician can know whether the sensor, the cable or the PLC is wrong.

## What Changes

- Convert the voltage over a known resistor to the current of the loop, and the current to the unit of the sensor.
- Say what the current means: normal, below or above the range, fault signalled by the sensor, or open loop.
- Work with the inputs of the MCP2221 and with an ADS1115.
- Show the uncertainty that comes from the resistor and the input, or say that it is not known.
- Read once or repeat, record it in the session, and show it in the report.
- Commands `loop read`, a file with the sensors of the user, and a screen in Glossa.
- A guide to connect it without damage, before any example.

It does not power the loop, generate a current, simulate a sensor, calibrate, or talk HART.

## Capabilities

### New Capabilities

- `current-loop`: Turns a measured voltage into the current of a 4 to 20 mA loop and the value of its sensor, with its state and its uncertainty.

### Modified Capabilities

- `glossa-gpio-adc`: a measurement can be shown as a current loop.

## Impact

- Adds pure calculations to `interpres-decoders`, and a file of sensors like the Modbus maps.
- The daemon only gets `DeclareLoop`, which records the settings of a loop and sends nothing. The measurements use the operations that exist.
- Changes the manual and the safety page.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-013, pc-205, pc-210, pc-511
- PRD references: none. The specification left the 4 to 20 mA loop for stage 2, with the ADC of the MCP2221 and a resistor
