# Tasks

## 1. The type

- [x] 1.1 Change `Profile` to recognition, steps and settings, with the BME280 moved to it, and update the guide `docs/chip-profiles.md`; verify that the tests of the BME280 pass without changes in their values, and that the example of the guide compiles.
- [x] 1.2 Adapt `read_chip` to the steps; verify with the simulated bus that each write asks for its authorization, that nothing is repeated, and that a chip that only reads never writes.
- [x] 1.3 Record the chosen chip and its settings, in `docs/api.md` and `docs/session-format/` too; verify that nothing is sent to the bus, that strange names are rejected, and with `just session-format`.

## 2. Chips, each with its document in `SOURCES.md`

- [x] 2.1 INA219; verify with the examples of its datasheet, negative current, a changed configuration, the overflow bit and no resistor.
- [x] 2.2 ADS1115; verify the bytes of every input and range with the table of its datasheet, both ends of the scale and a measurement that does not end.
- [x] 2.3 SHT31; verify with the CRC example of its datasheet (`0xBEEF` gives `0x92`), an altered byte in each value and both ends of the formulas.
- [x] 2.4 DS3231; verify 12 and 24 hours, the century, the stopped oscillator, dates that do not exist, negative temperatures and fixed bits that are wrong.

## 3. Command line

- [x] 3.1 Add the four chips and `--set`, also in scripts and `--json`; verify the notices, the exit codes and the equivalent command.
- [x] 3.2 Update `docs/protocols/i2c.md` and `docs/chip-profiles.md`, and run `just reference`; verify that the test of the documentation accepts its commands.

## 4. Glossa

- [x] 4.1 Show the settings, the notices and the date; verify at 360 and 1200 pixels with new reference pictures, and with the accessibility tests.
- [x] 4.2 Translate it to Spanish and describe it in `docs/glossa.md`; verify that no text lacks its translation.

## 5. Report, manual and wiki

- [x] 5.1 Show the notices and the settings in the report in both languages; verify with a session of each chip.
- [x] 5.2 Update the guide `find-an-i2c-sensor.md`, what it can do, what to buy, what was tested and both READMEs; verify with `docs/check`.
- [x] 5.3 Run `just wiki` and look at the changed pages; verify that every link works, and give Germán the commands to publish it.

## 6. Together

- [ ] 6.1 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 6.2 On the bench, with an MCP2221 and a board of each chip, compare the voltage and current with a multimeter, the temperature with another thermometer and the clock with this computer; verify with a session of each one, and write the differences in `what-was-tested.md`.
