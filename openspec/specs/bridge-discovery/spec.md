# bridge-discovery Specification

## Purpose
Reports which USB bridges are connected, which buses they offer and their limits, and notifies clients when anything changes.

## Requirements

### Requirement: Connection notice

The daemon SHALL notify every subscribed client when an allowed bridge connects or disconnects.

#### Scenario: Two clients

- **WHEN** two clients are subscribed and a bridge is connected
- **THEN** both receive the same bridge identifier and buses

### Requirement: Continuity on disconnect

Disconnecting a bridge MUST NOT stop the daemon or affect other bridges.

#### Scenario: Repeated disconnection

- **WHEN** a bridge is connected and disconnected twenty times
- **THEN** the daemon keeps responding and the final list matches what is attached

### Requirement: Declared limits

The daemon SHALL report known bridge limits and MUST mark any speed without a bench measurement as `unmeasured`.

#### Scenario: MCP2221 without measurements

- **WHEN** an MCP2221 is queried
- **THEN** it reports I2C fixed at 400 kHz per the driver and effective speed `unmeasured`

#### Scenario: Limits that are not of I2C

- **WHEN** a serial cable, a CAN adapter or a bridge with shared pins is queried
- **THEN** it reports who controls the RS-485 direction, that CAN needs a confirmed listen-only mode, or that GPIO and ADC share pins

### Requirement: Stable identity

The daemon SHALL distinguish two bridges of the same model by serial number or, if missing, by USB port.

#### Scenario: Identical bridges without serials

- **WHEN** two CP2112s without serials are on different ports
- **THEN** each has a different identifier
