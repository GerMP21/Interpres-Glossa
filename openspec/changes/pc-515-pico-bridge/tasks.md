# Tasks

## 1. The decision

- [x] 1.1 Write ADR 0017 and change in `CLAUDE.md` and `docs/roadmap.md` every place that excludes a microcontroller board; verify that no page still says the opposite, with a search in `docs/`, both READMEs and `CLAUDE.md`.

## 2. The board as a bridge

- [x] 2.1 Add the flag `pico` with its Cargo feature, in the configuration, Glossa's settings and the documentation; verify that a release build has it off and that Glossa shows it.
- [x] 2.2 Add the row and the new facts, with their sources in `crates/SOURCES.md`, and generate the udev rules; verify that only rules of this board are added, and with the test that compares `docs/bridges.md` with the table.
- [x] 2.3 List the board without buses when the flag is off; verify that the CH347 still keeps its serial port without its flag.
- [x] 2.4 Name the buses by the bridge; verify two I2C buses in both orders, four SPI chips and the same names after connecting again.
- [x] 2.5 Leave out the port of the analyzer and the GPIO chip of PWM; verify with one chip, two chips in both orders, and a node that cannot be read yet.
- [x] 2.6 Say what is missing or off, and whether the firmware is the one of RS-485; verify without module, with version 0.14, and with the second bus off.

## 3. Each bus

- [x] 3.1 I2C: verify in the simulated bus that the scan does not use writes without data, the errors `ENXIO`, `EIO`, `ETIMEDOUT` and `EAGAIN` with their own texts, that nothing is repeated, and update `docs/protocols/i2c.md`.
- [x] 3.2 SPI: reject transfers after a timeout until the board is connected again; verify that the other buses go on, and update `docs/protocols/spi.md`.
- [x] 3.3 ADC: offer only the channels of pins; verify 12 bits, that channel 3 is refused, and update `docs/protocols/adc.md`.
- [x] 3.4 GPIO: keep the lines of other buses; verify that the fake kernel receives no request for them, and update `docs/protocols/gpio.md`.
- [x] 3.5 Serial ports: refuse less than 96 baud; verify the four ports and their counted errors, and update `docs/protocols/uart.md` with the pins of each one.
- [x] 3.6 Glossa: show the board, its notice and its pins in both languages; verify at 360 and 1200 pixels with new pictures, and that the others do not change.

## 4. With the real drivers

- [x] 4.1 Compile the emulator at a fixed commit and the module for the kernel of the VM; verify that nothing of them is in Git nor in a package, and that `just separation` and `just deny` pass.
- [x] 4.2 Add the VM case: every bus, a second bus and SPI chip turned on, permissions, a second user without access, and disconnecting during a transfer; verify that it passes with the LTS kernel and the current one, and describe it in `tests/vm/README.md`.

## 5. Manual and wiki

- [x] 5.1 Write the page of the board: what to buy, install the firmware, the rule and the module, pins, what is off, sleep and 5 V; update `with-each-adapter.md`, `what-to-buy.md`, what it can do, what it cannot, what was tested, `docs/safety.md` and both READMEs; verify with `docs/check`.
- [x] 5.2 Run `just reference` and `just wiki`, and look at the changed pages; verify the links, and give Germán the commands to publish it.

## 6. Together

- [ ] 6.1 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 6.2 On the bench, with nothing connected: that the board appears with its module, and the levels of GP2 with a multimeter; verify with a session.
- [ ] 6.3 On the bench: a BME280 in each I2C bus, MISO joined to MOSI, TX joined to RX in each serial port and at a wrong speed, a known voltage in each ADC channel, and an LED while the computer sleeps, restarts and loses the cable; verify with a session of each one, and write the results in `what-was-tested.md`.
