# Tasks

## 1. Decoder

- [x] 1.1 Decode the number of a device and the answer of a DS18B20, with the datasheet in `SOURCES.md`; verify with its table of temperatures, the four resolutions, only ones, only zeros, each byte altered, 85 °C and values out of range.

## 2. The daemon

- [x] 2.1 Speak the netlink protocol of 1-Wire; verify with recorded messages, an answer of another request, a cut one and a kernel without it.
- [x] 2.2 Find the bus of an allowed bridge and name it again before each use; verify a bus that is off, one of the computer, and a number that changed.
- [x] 2.3 Search and measure with permission, a declared voltage and a previous record; verify without permission, without a session, with two devices, a device that leaves in the middle, and that each command is sent once. Update `docs/api.md`.
- [x] 2.4 Describe the operations in the published format; verify with `just session-format`, and update `CLAUDE.md` and the pages that say that there is no 1-Wire.

## 3. Clients and report

- [x] 3.1 Add the commands to search and to read, with `--json` and in scripts; verify the notices and the exit codes, and write `docs/protocols/one-wire.md` with `just reference`.
- [x] 3.2 Add the page of Glossa in both languages; verify permission, a bus that is off and an old value, at 360 and 1200 pixels with new pictures, and update `docs/glossa.md`.
- [x] 3.3 Show the temperatures in the report in both languages; verify with a session with a doubtful value.

## 4. With the real drivers

- [x] 4.1 Add 1-Wire to the case of the board, as the service with its restrictions; verify both thermometers, the number of resets, and that the daemon needs no other capability.

## 5. Manual and wiki

- [x] 5.1 Write the guide of a thermometer, with its resistor and its supply, update `what-to-buy.md`, what it can do, what it cannot, what was tested and both READMEs, and run `just wiki`; verify with `docs/check`, and give Germán the commands to publish it.

## 6. Together

- [ ] 6.1 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 6.2 On the bench, two DS18B20 against another thermometer, and then without the resistor, with a cut wire and with the line shorted; verify with a session of each one, and write the results in `what-was-tested.md`.
