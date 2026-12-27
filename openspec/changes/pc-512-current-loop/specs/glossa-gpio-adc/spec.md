# Spec Delta

## ADDED Requirements

### Requirement: Loop measurement

Glossa SHALL show an analog input as a current loop when the user declares its resistor, with the state of the loop as text, the current, the value of the sensor and the voltage that they come from.

#### Scenario: Fault of the sensor

- **WHEN** the current is in the fault zone
- **THEN** the state says so with text and a shape, and not only with a color, and no value of the sensor appears

#### Scenario: Before connecting

- **WHEN** the user opens the loop measurement for the first time in a session
- **THEN** how to connect it and what it can damage appear before the action to measure
