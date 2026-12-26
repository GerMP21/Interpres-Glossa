# serial-speed-detection Specification

## Purpose
Estimates the speed of an unknown serial port by listening only, and shows the evidence so the technician can decide.

## Requirements

### Requirement: Passive detection

Detection MUST NOT transmit bytes.

#### Scenario: Silent equipment

- **WHEN** nothing arrives while detecting
- **THEN** the result is "no traffic" and nothing was transmitted

### Requirement: Candidates with evidence

The daemon SHALL return candidate speeds ordered by confidence, with the bytes that support each one.

#### Scenario: Boot text

- **WHEN** a router repeats text at 115200 baud
- **THEN** 115200 ranks first with a readable sample

### Requirement: Insufficient result

The daemon MUST report that it could not decide when the evidence is insufficient.

#### Scenario: Binary data

- **WHEN** traffic resembles random data at every speed
- **THEN** no speed is chosen automatically
