# Tasks

## 1. Bridge

- [ ] 1.1 Add identifier, limits and warning; verify with a sample sysfs tree.
- [ ] 1.2 Create the binding rule; verify with `udevadm test` that it does not affect other SPI controllers.

## 2. Hardware

- [ ] 2.1 Measure CS, CLK and MOSI voltage without a chip; verify and record the programmer model.
- [ ] 2.2 Run the loop and read the JEDEC ID of a 3.3 V flash; verify one hundred identical repetitions.
- [ ] 2.3 Add the CH341A to `docs/bridges.md`; verify that limits and voltage appear.
