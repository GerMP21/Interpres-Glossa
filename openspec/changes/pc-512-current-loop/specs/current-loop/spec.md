# Spec Delta

## Purpose

Turns a voltage measured over a known resistor into the current of a 4 to 20 mA loop and the value of its sensor, with what that current means and how certain it is.

## ADDED Requirements

### Requirement: Declared resistor

The system MUST ask for the value of the resistor and MUST NOT assume it. The result SHALL show the voltage, the resistor and the current.

#### Scenario: Middle of the range

- **WHEN** 1.200 V is measured over a resistor declared as 100 Ω
- **THEN** the current is 12.00 mA, and the result shows both numbers that gave it

#### Scenario: No resistor

- **WHEN** a loop is read without the value of the resistor
- **THEN** it is rejected before measuring

### Requirement: Value of the sensor

The system SHALL convert the current to the unit of the sensor when the user gives the values for 4 and 20 mA, and MUST NOT show a value of the sensor without them.

#### Scenario: Pressure sensor

- **WHEN** a sensor of 0 to 10 bar gives 12 mA
- **THEN** the result is 5 bar

#### Scenario: Unknown sensor

- **WHEN** the user does not give the range of the sensor
- **THEN** only the current and the percentage are shown

### Requirement: State of the loop

The system SHALL say in which zone the current is: normal from 4 to 20 mA, at the limit from 3.8 to 20.5, unclear between that and a fault, fault at 3.6 mA or less and at 21 mA or more, and possible open loop under 0.5 mA.

#### Scenario: Fault of the sensor

- **WHEN** the current is 3.5 mA
- **THEN** the result says that the sensor may be signalling a fault, and shows no value of the sensor

#### Scenario: Open loop

- **WHEN** the current is 0.0 mA
- **THEN** the result says that the loop may be open or without power, and what to check, and does not say that the sensor is faulty

### Requirement: Saturated input

The system MUST NOT calculate a current from a voltage that is at the end of the scale of the input, or whose reference is not known.

#### Scenario: End of the scale

- **WHEN** the input returns its highest number
- **THEN** the result says that the voltage is over what the input can measure, and that a smaller resistor or another range is needed

### Requirement: Resistor that fits

The system MUST warn, before measuring, if 21 mA over the declared resistor would exceed the range of the input or its supply.

#### Scenario: Resistor that is too big

- **WHEN** 250 Ω is declared for an input that accepts 3.3 V
- **THEN** the user is told that 21 mA gives 5.25 V, and that it can damage the input

### Requirement: Honest uncertainty

The system SHALL show the uncertainty that comes from the declared tolerance of the resistor and the step of the input, and MUST say that the reference was not compared with an instrument.

#### Scenario: Resistor of 1 percent

- **WHEN** the tolerance is declared as 1 %
- **THEN** the current is shown with at least that uncertainty

#### Scenario: Tolerance not given

- **WHEN** the tolerance is not declared
- **THEN** the result says that the uncertainty is not known

### Requirement: Repeated reading

The system SHALL repeat a reading with a chosen interval of one second or more until it is stopped, and MUST mark each reading that failed without filling it with another.

#### Scenario: Failed reading

- **WHEN** one of the readings fails
- **THEN** the series shows a gap with its error, and its lowest and highest values do not include it

### Requirement: File of sensors

The system SHALL read a file with the name, the range, the unit, the resistor and the input of each sensor, and MUST reject one that is incomplete or contradictory with the line that is wrong.

#### Scenario: Range without width

- **WHEN** a sensor has the same value for 4 and 20 mA
- **THEN** the file is rejected, naming the sensor

### Requirement: Settings in the session

The session MUST keep the settings of a loop before its readings, and MUST keep the measured voltages. A correction MUST be a new record, and the report SHALL show the values with the last settings, together with the ones that were corrected.

#### Scenario: Wrong resistor

- **WHEN** a loop was measured with a resistor declared as 100 Ω, and the user corrects it to 96 Ω while the session is open
- **THEN** the report calculates the current again with 96 Ω, shows both resistors, and the recorded voltages are the same
