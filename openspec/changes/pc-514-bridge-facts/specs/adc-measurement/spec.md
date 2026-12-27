# Spec Delta

## MODIFIED Requirements

### Requirement: Read in volts

The daemon SHALL report voltage, raw value, its lowest and highest possible values, scale and reference for each reading, with the resolution of that bridge.

#### Scenario: Battery reading

- **WHEN** a channel with a known scale is read
- **THEN** the voltage equals the raw value, plus the offset if the kernel gives one, times the scale

#### Scenario: Converter of 12 bits

- **WHEN** a converter of 12 bits gives 2048 and the user declared a reference of 3.3 V
- **THEN** the voltage is 1.65 V, the highest value is 4095 and the reading is not marked as saturated

#### Scenario: Negative value

- **WHEN** a converter that can give negative values gives -100 with a scale of 0.5 mV
- **THEN** the voltage is -0.05 V

### Requirement: Unknown reference

The daemon MUST NOT calculate volts if it does not know the scale. It MUST decide whether the scale of the kernel is valid by what is known about that bridge, and not by its size.

#### Scenario: Missing scale

- **WHEN** the kernel does not expose a scale
- **THEN** only the raw value is returned with a missing-reference notice

#### Scenario: Ambiguous scale

- **WHEN** the MCP2221 driver reports the scale that it uses for two different references
- **THEN** only the raw value is returned, unless the user declares the reference

#### Scenario: Small scale

- **WHEN** a bridge whose scale is reliable reports 0.8 mV for each step
- **THEN** the volts are calculated with it

### Requirement: Range

The daemon SHALL mark readings at an end of the range of the bridge as possibly saturated.

#### Scenario: Maximum value

- **WHEN** the channel returns the raw maximum
- **THEN** the result includes a saturation warning

#### Scenario: Minimum of a converter with sign

- **WHEN** a converter that can give negative values returns its raw minimum
- **THEN** the result includes a saturation warning

## ADDED Requirements

### Requirement: Impossible value

The daemon MUST reject a raw value that the converter of the bridge cannot give, and MUST NOT calculate volts from it.

#### Scenario: More bits than expected

- **WHEN** a bridge with 10 bits returns 3000
- **THEN** the reading fails, and the error says the value and the range that was expected

### Requirement: Reference of the bridge

The daemon SHALL accept only a declared reference that the bridge can have, and SHALL say its limits when it rejects one.

#### Scenario: Reference out of range

- **WHEN** 5 V is declared as the reference of a bridge that works only with 3.3 V
- **THEN** it is rejected with the references that are possible

### Requirement: Channels

The daemon SHALL list the channels that a bridge has, without reading them.

#### Scenario: Fewer channels

- **WHEN** an MCP2221 has only one analog pin
- **THEN** the list has only channel 0
