# Proposal

## Why

Interpres shows values with units for only one I2C chip, the BME280. Four more cover common jobs: current and voltage, analog inputs, temperature and humidity, and the clock of a board.

## What Changes

- New profiles: INA219 (current and voltage), ADS1115 (four analog inputs), SHT31 (temperature and humidity) and DS3231 (date, time and temperature).
- **Chips without an identifier.** None of the four has one, so Interpres says that the chip could not be confirmed, and checks what it can.
- Settings that the chip cannot know, such as the shunt resistor of an INA219 or the input of an ADS1115.
- Verify the CRC of the chips that send one.
- Measurements that need a command, always through the existing authorization to write.

It does not set the clock, change stored settings, use the alarms, or measure continuously.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `chip-profiles`: chips without an identifier, settings of the user, checksums and new values.
- `glossa-i2c`: the settings of a profile, and its marks.

## Impact

- Changes the type `Profile` of `interpres-decoders`, which is public but not published.
- Changes how the shared code, the commands and Glossa read a chip. The daemon only gets a method that records which chip the user chose, for the reports.
- Adds the four datasheets to the `SOURCES.md` of the decoders.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-015, pc-204
- PRD references: it extends RF-33
