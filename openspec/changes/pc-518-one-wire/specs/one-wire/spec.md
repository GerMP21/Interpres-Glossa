# Spec Delta

## Purpose

Finds 1-Wire devices and reads known thermometers through a USB bridge, with permission for everything that is sent and without presenting a doubtful value as good.

## ADDED Requirements

### Requirement: Permission to send

The daemon MUST require authorization and a declared voltage before a search or a measurement, and MUST record each one before it is sent.

#### Scenario: Read a temperature

- **WHEN** a client asks for the temperature of a device without permission
- **THEN** nothing is sent, and the reason says that measuring writes to the bus

### Requirement: Search

The daemon SHALL list the devices that answer, each with its number, its family and whether its number is valid.

#### Scenario: Two thermometers

- **WHEN** two DS18B20 are connected
- **THEN** both numbers appear with their family

#### Scenario: Nobody answers

- **WHEN** no device answers
- **THEN** the result is "no response observed", and suggests checking the pull-up resistor and the supply

### Requirement: Temperature

The daemon SHALL return the temperature of a DS18B20 with its resolution, after checking the CRC of the answer.

#### Scenario: Below zero

- **WHEN** the device answers `5e ff` as its temperature, with a valid CRC
- **THEN** the result is -10.125 °C

#### Scenario: Unknown family

- **WHEN** the temperature of a device of another family is requested
- **THEN** it is rejected before anything is sent

### Requirement: Doubtful answers

The system MUST NOT give a temperature from an answer with a wrong CRC, with only ones or only zeros, or out of the range of the device, and MUST mark the value that a thermometer has before its first measurement.

#### Scenario: Cut wire

- **WHEN** the answer has only ones
- **THEN** there is no temperature, and the error says that nobody answered

#### Scenario: Shorted line

- **WHEN** the answer has only zeros, whose CRC is formally valid
- **THEN** there is no temperature, and the error says that the line may be shorted

#### Scenario: 85 degrees

- **WHEN** the value is exactly 85 °C
- **THEN** it is shown with the notice that the thermometer may not have measured

### Requirement: One time

The daemon MUST send each command once, and MUST NOT use an interface of the kernel that repeats it.

#### Scenario: Failed measurement

- **WHEN** the device stops answering during a measurement
- **THEN** the error is returned, and the bus shows only one attempt

### Requirement: Only the bus of a bridge

The daemon MUST use only a 1-Wire bus that belongs to an allowed bridge.

#### Scenario: Internal bus

- **WHEN** the computer has another 1-Wire bus
- **THEN** it is not listed, and nothing is sent to it
