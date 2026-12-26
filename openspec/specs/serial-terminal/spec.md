# serial-terminal Specification

## Purpose
Listens and transmits on UART and RS-232 ports with explicit parameters, live output and a complete record.

## Requirements

### Requirement: Port parameters

The daemon SHALL apply the requested speed and format and MUST reject the opening if the driver does not accept them.

#### Scenario: Unsupported speed

- **WHEN** the driver does not accept the requested speed
- **THEN** opening fails and no nearby speed is used silently

### Requirement: Live reception

The daemon SHALL deliver received bytes unaltered, with their reception time.

#### Scenario: Non-text data

- **WHEN** bytes that are not valid UTF-8 arrive
- **THEN** the original bytes are kept and can be viewed in hexadecimal

### Requirement: Authorized transmission

The daemon MUST require write authorization before sending bytes.

#### Scenario: Listening only

- **WHEN** a client monitors without sending
- **THEN** no authorization is requested and no byte is transmitted

### Requirement: Reception errors

The daemon SHALL report framing, parity and overrun errors when the driver exposes them, and MUST state when it does not.

#### Scenario: Driver without counters

- **WHEN** the cable does not expose errors
- **THEN** the session marks reception errors as unavailable
