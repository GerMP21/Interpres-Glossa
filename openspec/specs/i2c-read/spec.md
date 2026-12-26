# i2c-read Specification

## Purpose
Finds I2C devices and reads their registers through USB bridges, returning exactly what the kernel reported.

## Requirements

### Requirement: Scan

The daemon SHALL scan the non-reserved 7-bit addresses and distinguish response, absence and error.

#### Scenario: Sensor present

- **WHEN** a device answers at 0x76
- **THEN** the scan reports 0x76 as present

#### Scenario: Bus not working

- **WHEN** every address fails with an error other than NACK
- **THEN** a bus failure is reported instead of an empty list

#### Scenario: Bridge that cannot tell them apart

- **WHEN** no address answers on a CP2112, whose driver reports silence and a stuck bus alike
- **THEN** the result states that there may be no devices or the bus may be stuck

### Requirement: Scan warning

The system SHALL state that scanning generates traffic and can affect some devices.

#### Scenario: First scan

- **WHEN** a user requests the first scan of the session
- **THEN** the result includes the warning and the method used per address

### Requirement: Register read

The daemon SHALL read the requested number of bytes from an 8- or 16-bit register and MUST report any short read as an error.

#### Scenario: Successful read

- **WHEN** 2 bytes are read from register 0xD0
- **THEN** exactly 2 bytes are returned and recorded in the session

### Requirement: Transfer limits

The daemon MUST reject a transfer larger than the bridge allows instead of silently splitting it.

#### Scenario: CP2112 limit exceeded

- **WHEN** 600 bytes are requested in one CP2112 transfer
- **THEN** it is rejected with the 512-byte limit
