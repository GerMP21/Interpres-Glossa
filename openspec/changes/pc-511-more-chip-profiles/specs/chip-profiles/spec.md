# Spec Delta

## MODIFIED Requirements

### Requirement: Identification

A profile MUST check the chip identifier before showing values. If the chip has none, the result MUST say that the chip could not be confirmed, next to its values.

#### Scenario: Different chip at 0x76

- **WHEN** the identifier belongs to a BMP280
- **THEN** it is reported as not being a BME280 and no humidity is shown

#### Scenario: Chip without an identifier

- **WHEN** an INA219 is read
- **THEN** its values appear with the notice that the chip has no identifier and that another one can answer at that address

## ADDED Requirements

### Requirement: Impossible content

A profile for a chip without an identifier MUST check the bits whose value its datasheet fixes, and MUST NOT show values if they do not match.

#### Scenario: Another chip at the address of the clock

- **WHEN** the registers of a DS3231 have bits that must be 0 and are 1, or a date that does not exist
- **THEN** no date is shown, and the result says that this does not look like a DS3231

### Requirement: Checksum of the chip

If the chip sends a checksum, the profile MUST verify it before it shows a value.

#### Scenario: Altered byte

- **WHEN** one byte of an SHT31 does not match its CRC
- **THEN** no value is shown, and the result says which one failed

### Requirement: Settings of the user

A profile that needs something that the chip cannot say MUST ask for it, and MUST NOT assume it. The result SHALL show the setting that was used.

#### Scenario: Shunt not given

- **WHEN** an INA219 is read without the value of its shunt resistor
- **THEN** both voltages are shown, and the current says that it needs the resistor

#### Scenario: Shunt given

- **WHEN** the shunt is declared as 0.1 Ω and its voltage is 10 mV
- **THEN** the current is 100 mA, and the result says that it was calculated with 0.1 Ω

### Requirement: End of the scale

A profile MUST mark a value that is at the end of the scale of the chip as possibly saturated.

#### Scenario: Input over the range

- **WHEN** an ADS1115 returns the highest number of its range
- **THEN** the voltage is marked as possibly saturated, and a wider range is suggested

### Requirement: Clock that stopped

The system SHALL say when a clock reports that it stopped, and MUST NOT present its date as correct. It MUST NOT change the clock.

#### Scenario: Battery replaced

- **WHEN** a DS3231 reports that its oscillator stopped
- **THEN** its date appears with the notice that it is not reliable

#### Scenario: Working clock

- **WHEN** the clock never stopped
- **THEN** its date and its difference with this computer are shown, without assuming a time zone

### Requirement: Chosen chip in the session

The session MUST keep which chip the user chose and its settings, before the bytes that were read. A report MUST NOT show values of a chip without an identifier that nobody chose.

#### Scenario: Report of an INA219

- **WHEN** a session has a reading of an INA219 with a shunt of 0.1 Ω
- **THEN** its report shows the current, the resistor and that the chip could not be confirmed

#### Scenario: The same bytes without a choice

- **WHEN** somebody read the same registers one by one, without saying which chip it is
- **THEN** the report shows no value for them, and the bytes stay in the session

#### Scenario: Bytes that were rejected

- **WHEN** the user chose a DS3231 and the bytes that were read cannot be of one
- **THEN** the report says so, with its records, and shows no value
