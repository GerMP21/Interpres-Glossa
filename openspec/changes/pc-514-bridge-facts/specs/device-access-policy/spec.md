# Spec Delta

## ADDED Requirements

### Requirement: Voltage of the bridge

The daemon MUST reject a declared voltage that the bridge is known not to support, before anything is sent. If its voltages are not known, it SHALL accept the usual ones and say that the bridge was not checked.

#### Scenario: 5 V on a bridge of 3.3 V

- **WHEN** 5 V is declared for a bus of a bridge that only supports 3.3 V
- **THEN** it is rejected with the voltage that the bridge supports, and later writes lack a declared voltage, even if another one was declared before

#### Scenario: Unknown board

- **WHEN** 5 V is declared for a serial cable whose levels depend on its board
- **THEN** it is accepted, with a notice to check the levels of the cable

#### Scenario: Bus that only listens

- **WHEN** 5 V is declared for a logic analyzer, which never puts a voltage on the circuit
- **THEN** it is accepted without that notice, since the limits of the analyzer say what its inputs accept

### Requirement: Lines that the bridge keeps

The daemon MUST reject reading or changing a GPIO line that the bridge needs for itself or for another of its buses.

#### Scenario: Line of another bus

- **WHEN** a client asks to change a line that belongs to the SPI bus of the same bridge
- **THEN** it is rejected with the reason and the line is not requested from the kernel

### Requirement: Minimum firmware

The daemon MUST NOT open a bus of a bridge whose firmware is older than the minimum known to work, and SHALL show the bridge with the version that it needs.

#### Scenario: Old firmware

- **WHEN** a bridge that needs version 0.14 is connected with version 0.12
- **THEN** it appears in the list with both versions, and its buses are rejected with that reason

#### Scenario: Unreadable version

- **WHEN** the version of that bridge cannot be read
- **THEN** its buses are rejected too

### Requirement: Needed driver

The daemon MUST NOT offer a bus with a driver of the kernel that is not the one whose facts are known, and SHALL say which driver that bridge needs.

#### Scenario: Another driver

- **WHEN** the I2C bus of a bridge that needs its own driver has a generic one
- **THEN** that bus is not offered, the limits of the bridge name the driver, and its serial port still works
