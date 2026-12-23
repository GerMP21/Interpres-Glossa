# Tasks

## 1. Profile

- [ ] 1.1 Define the format and BME280 profile; verify compensation with vectors calculated from the datasheet.
- [ ] 1.2 Implement identification and missing-data handling; verify BME280, BMP280 and interrupted reads.

## 2. Client

- [ ] 2.1 Add `i2c profile`; verify values, bytes and the authorization request with the fake adapter; the kernel check is in `pc-900`.
- [ ] 2.2 Document how to add a profile; verify by following the guide with a fictional test chip.
