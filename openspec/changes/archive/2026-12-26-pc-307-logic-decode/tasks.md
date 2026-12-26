# Tasks

## 1. Decoding

- [x] 1.1 Implement the `.sr` reader; verify normal, truncated, oversized and hostile files.
- [x] 1.2 Implement I2C, SPI and UART in `interpres-decoders`; verify with captures containing known messages and record the sources in `SOURCES.md`.
- [x] 1.3 Implement position, incomplete data and rate warning; verify each case with synthetic captures.
- [x] 1.4 Compare with `sigrok-cli` over the same captures; verify that every difference is explained by the specification.

## 2. Client

- [x] 2.1 Add `logic decode`; verify readable output, JSON and that the `.sr` hash stays the same.
- [x] 2.2 Extend the analyzer documentation with sample rate selection; verify the three examples.
