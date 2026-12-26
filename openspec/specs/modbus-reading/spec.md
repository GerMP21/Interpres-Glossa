# modbus-reading Specification

## Purpose
Reads data from Modbus RTU devices when there is no other master, while preventing any function that writes to the device.

## Requirements

### Requirement: Read functions only

The product MUST transmit only functions 01, 02, 03 and 04, and MUST NOT contain a way to send write functions.

#### Scenario: Write function

- **WHEN** a client requests function 06
- **THEN** the request is rejected before opening the port for transmission

### Requirement: Prior listening

The daemon MUST listen before the first request and refuse to transmit if it detects another master.

#### Scenario: Active PLC

- **WHEN** valid requests are heard during prior listening
- **THEN** active reading is refused and passive listening is suggested

### Requirement: Explicit confirmation

The daemon MUST obtain confirmation stating that reading transmits on the bus.

#### Scenario: No confirmation

- **WHEN** the user requests a read and does not confirm
- **THEN** no byte is transmitted

### Requirement: Validated response

The daemon SHALL validate address, function, length and CRC before returning registers.

#### Scenario: Response from another device

- **WHEN** the response has a different address
- **THEN** it is discarded and reported as an error

### Requirement: Traffic appears later

The daemon MUST suspend reads if it detects another master's traffic.

#### Scenario: Master powers on

- **WHEN** another master's request is heard between reads
- **THEN** reading stops and must be confirmed again
