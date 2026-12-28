# Tasks

## 1. The table

- [x] 1.1 Add the facts to the table, with "not known" where no document says it, and a simulated bridge that has all of them; verify that the udev rules do not change, that every known fact has its source in `crates/SOURCES.md`, and that a release build rejects the simulated bridge.
- [x] 1.2 Show them as limits and update `docs/bridges.md`; verify with the test that compares that page with the table.

## 2. ADC

- [x] 2.1 Calculate with the facts of the bridge, the offset and the sign, and refuse impossible values; verify the MCP2221 with its tests and the same volts as before, and 12 bits, a scale under 1 mV, an ignored scale, both ends of the range and a negative value.
- [x] 2.2 Add `min_raw`, the signed values and `Channels` to the API, the client and the published format, with `docs/api.md`; verify with `just session-format`, and by reading an old session.
- [x] 2.3 Adapt the commands, the reports, the scripts and the loops of 4 to 20 mA; verify with the sample sessions, whose reports must not change, and update `docs/protocols/adc.md` and `current-loop.md`.
- [x] 2.4 In Glossa, use the channels of the bridge and its notes, in both languages; verify with a bridge of four channels, that no text about GP1 appears with it, and that the reference pictures of the MCP2221 only change where intended.

## 3. Voltage, lines, firmware and drivers

- [x] 3.1 Refuse voltages that the bridge does not support, and say when it is not known; verify that a refused one leaves writes without a declared voltage, and update `docs/api.md` and the texts of Glossa.
- [x] 3.2 Refuse kept lines and show their reason in the CLI and Glossa; verify that the fake kernel receives no request, and update `docs/protocols/gpio.md`.
- [x] 3.3 Take the reason for the lack of edges from the table; verify that the CP2112 and the MCP2221 give the same texts as today.
- [x] 3.4 Refuse old firmware; verify older, equal, newer and unreadable versions, and that the serial port is refused too.
- [x] 3.5 Offer a bus only with the driver that it needs; verify the right driver, another one and none, that the other buses stay, and that the limits say which one is missing.

## 4. I2C and serial

- [x] 4.1 Accept a variable I2C clock, read from the kernel; verify the current clock, another one, one that cannot be read and the settings of the session, and that the fixed ones answer as today, and update `docs/protocols/i2c.md`.
- [x] 4.2 Report serial errors as available only when both sources say it, and still show the ones that are counted; verify the three states in the terminal, Modbus and the reports, and update `docs/protocols/uart.md`.
- [x] 4.3 Give the detection no count from unconfirmed bridges; verify that binary data with zeros chooses no speed and that text still does.

## 5. Together

- [x] 5.1 Update the guide, both READMEs if they mention it, `docs/reference` and the wiki with `just reference` and `just wiki`; verify with `docs/check`, look at the changed pages, and give Germán the commands to publish it.
- [x] 5.2 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 5.3 On the bench, send at a wrong speed to each serial bridge and look at its counters; verify with a session of each one, and write in the table which ones count.
