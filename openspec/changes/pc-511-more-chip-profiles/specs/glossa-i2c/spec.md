# Spec Delta

## ADDED Requirements

### Requirement: Settings of a chip

Glossa SHALL ask for the settings of a profile before it reads the chip, with their units and limits, and SHALL show with the values which ones were used.

#### Scenario: Input of an ADS1115

- **WHEN** the user chooses the ADS1115
- **THEN** the input and the range can be chosen before the measurement, and the highest voltage that the chip accepts is explained

### Requirement: Unconfirmed chip

Glossa MUST show with text, next to the values, that a chip without an identifier could not be confirmed.

#### Scenario: Read an INA219

- **WHEN** its values appear
- **THEN** the notice is visible without opening any detail
