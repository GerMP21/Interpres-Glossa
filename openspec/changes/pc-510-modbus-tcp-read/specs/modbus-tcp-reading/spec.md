# Spec Delta

## Purpose

Reads one Modbus device over the network with functions that cannot write, after an explicit confirmation, without repeating requests or loading the device.

## ADDED Requirements

### Requirement: Read functions only over the network

The product MUST send only functions 01, 02, 03 and 04 over Modbus TCP, and MUST NOT contain a way to send any other.

#### Scenario: Write function

- **WHEN** a client requests function 06 for a network device
- **THEN** the request is rejected before any connection is opened

### Requirement: Confirmation for each device

The daemon MUST obtain a confirmation before it connects, which names the address, the port and the unit, and says that reading transmits and that Interpres cannot know who else uses the device.

#### Scenario: Not confirmed

- **WHEN** the user does not confirm
- **THEN** no connection is opened

#### Scenario: Another device

- **WHEN** a confirmed client asks for another address, port or unit
- **THEN** a new confirmation is requested

### Requirement: Only the chosen device

The system MUST connect only to the address and port that the user wrote, and MUST NOT offer a way to search addresses, ports or units.

#### Scenario: Name with several addresses

- **WHEN** the user writes a name that has several addresses
- **THEN** one is used, and the confirmation and the session say which

### Requirement: One request at a time

The daemon MUST send one request at a time to a device, and MUST leave at least 100 ms between requests and one second between repeated readings.

#### Scenario: Two clients

- **WHEN** two clients ask to read the same address and port
- **THEN** the second one is rejected as busy

#### Scenario: Interval that is too short

- **WHEN** a client asks to repeat a reading every 200 ms
- **THEN** it is rejected with the shortest interval that is allowed

### Requirement: Validated network response

The daemon MUST validate the transaction, the protocol, the length, the unit and the function of a response before it returns registers.

#### Scenario: Response to another request

- **WHEN** a response has another transaction identifier
- **THEN** it is discarded and counted, and no register is shown from it

#### Scenario: Refused by the device

- **WHEN** the device answers with an exception
- **THEN** its number and meaning are returned, and no value

### Requirement: No repetition

The daemon MUST NOT repeat a request by itself. After a timeout it MUST close the connection, so that a late response cannot pass for another one.

#### Scenario: The device does not answer

- **WHEN** no response arrives in the time allowed
- **THEN** the result says that no response was observed, the connection is closed, and nothing else is sent

### Requirement: Recorded before it is sent

Each request MUST be recorded before it is sent, with the address, the unit, the function and the registers. If it cannot be recorded, it MUST NOT be sent.

#### Scenario: Full disk

- **WHEN** the record cannot be written
- **THEN** the request is not sent and the error says why

### Requirement: Limits of the network

The system MUST say that Modbus TCP does not identify who answers nor protect the data, and that a unit behind a gateway shares a serial line with others.

#### Scenario: Device behind a gateway

- **WHEN** the user chooses a unit from 1 to 247
- **THEN** the confirmation says that a gateway can pass the request to a serial network that has another master

### Requirement: Off with the flag of Modbus

The system SHALL reject reading over the network while the flag `modbus_read` is off.

#### Scenario: Flag off

- **WHEN** a reading is requested with the flag off
- **THEN** it is rejected with the name of the flag, and no connection is opened
