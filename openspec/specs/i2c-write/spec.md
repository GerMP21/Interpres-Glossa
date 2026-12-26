# i2c-write Specification

## Purpose
Writes to I2C devices with authorization, bridge limits and warnings before operations that could alter memories.

## Requirements

### Requirement: I2C write

The daemon SHALL write the requested bytes only after authorization and MUST report the kernel's result.

#### Scenario: Confirmed write

- **WHEN** an authorized client writes 0x27 to register 0xF4
- **THEN** the device receives that value and the operation is recorded

### Requirement: Memory warning

The daemon MUST require specific confirmation when writing to addresses 0x50 through 0x57.

#### Scenario: Possible EEPROM

- **WHEN** 0x50 is written without specific confirmation
- **THEN** the operation is rejected with an explanation of the risk

### Requirement: No retries

The daemon MUST NOT automatically repeat a failed write.

#### Scenario: Timeout

- **WHEN** a write does not respond in time
- **THEN** an unknown outcome is reported and the write was sent once

### Requirement: Combined transfer

The daemon SHALL perform a write followed by a read without releasing the bus when the bridge supports it.

#### Scenario: Unsupported combination

- **WHEN** three messages are requested on an MCP2221
- **THEN** it is rejected with the largest supported combination
