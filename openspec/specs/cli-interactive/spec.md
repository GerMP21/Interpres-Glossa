# cli-interactive Specification

## Purpose
Expresses bus transfers in a short interactive syntax, under the same safety rules as every other client.

## Requirements

### Requirement: Transfer syntax

The CLI SHALL interpret `[` as start, `]` as stop, `r:N` as a read of N bytes and numbers as bytes to write.

#### Scenario: Register read

- **WHEN** `[0x50 0x00 r:8]` is entered in I2C mode
- **THEN** register 0x00 is sent to device 0x50 and 8 bytes are read

### Requirement: I2C address

In I2C mode the first number MUST be interpreted as a 7-bit address.

#### Scenario: Address out of range

- **WHEN** `[0xA0 r:1]` is entered
- **THEN** it is rejected, explaining that a 7-bit address is expected, without converting it

### Requirement: Syntax error

The CLI MUST point to the error position and MUST NOT execute any part of an invalid line.

#### Scenario: Unclosed bracket

- **WHEN** `[0x50 0x00` is entered
- **THEN** the end of the line is marked and there is no bus traffic

### Requirement: Equivalent safety

Interactive mode SHALL apply the same authorization and limits as other clients.

#### Scenario: Write not permitted

- **WHEN** a data transfer is entered and authorization is denied
- **THEN** it is not executed and interactive mode stays open
