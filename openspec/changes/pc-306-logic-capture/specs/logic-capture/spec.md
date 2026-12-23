# Spec Delta

## Purpose

Captures digital signals with supported USB analyzers and saves only actual samples in sigrok format.

## ADDED Requirements

### Requirement: Capture

The system SHALL capture the requested channels, rate and duration in a `.sr` file that PulseView can open.

#### Scenario: Known signal

- **WHEN** a 1 kHz signal is captured at 1 MHz
- **THEN** the file opens in PulseView and contains 1 ms periods within the analyzer's tolerance

### Requirement: Unsupported settings

The system MUST reject a sample rate the analyzer does not offer.

#### Scenario: Excessive rate

- **WHEN** a higher rate than the maximum is requested
- **THEN** it is rejected with the available rates

### Requirement: Incomplete capture

The system MUST mark a capture incomplete if fewer samples arrive than requested.

#### Scenario: Saturated USB

- **WHEN** the analyzer stops due to overflow
- **THEN** captured samples are kept and the missing amount is shown

### Requirement: Limited exception

Direct USB access MUST be limited to recognized analyzers.

#### Scenario: Another USB device

- **WHEN** an unrecognized device is connected
- **THEN** the daemon has no permission to open it

### Requirement: Actual samples

`.sr` files MUST NOT be generated from bridge transactions.

#### Scenario: I2C session

- **WHEN** a session used only an MCP2221
- **THEN** it contains no `.sr` file
