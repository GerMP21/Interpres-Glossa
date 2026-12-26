# glossa-gpio-adc Specification

## Purpose
Controls GPIO lines and shows analog measurements while keeping active outputs and measurement limits visible.

## Requirements

### Requirement: Line state

Glossa SHALL show each line's function, direction and last known level.

#### Scenario: Unknown state

- **WHEN** the bridge disconnects
- **THEN** lines show "unknown" instead of the last level as current

### Requirement: Deliberate output

Switching a line to output MUST be a separate action from changing its level.

#### Scenario: Tap on an input

- **WHEN** the user taps a line configured as input
- **THEN** its options open and no output is activated

### Requirement: Active outputs

Glossa MUST keep a notice visible while outputs are active and SHALL offer to release them all.

#### Scenario: Leaving the screen

- **WHEN** the user goes Home with an active output
- **THEN** the notice stays visible with the release action

### Requirement: Measurement

Each ADC reading SHALL show volts, reference and warnings.

#### Scenario: Possible saturation

- **WHEN** a reading is at the maximum
- **THEN** the value appears with the saturation warning
