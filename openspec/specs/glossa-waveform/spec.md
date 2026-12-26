# glossa-waveform Specification

## Purpose
Displays large logic captures with decoding and time measurement, by touch or keyboard, without loading the interface.

## Requirements

### Requirement: Visible window

Drawing SHALL stay smooth regardless of the total capture length.

#### Scenario: Long capture

- **WHEN** a 100-million-sample capture is opened
- **THEN** zooming and panning maintain at least 30 frames per second on the reference PC

### Requirement: No hidden pulses

The view MUST show that there was activity when several edges fit in one pixel.

#### Scenario: Narrow pulse

- **WHEN** a one-sample pulse is viewed at minimum zoom
- **THEN** a visible activity mark appears

### Requirement: Annotations

Glossa SHALL align messages and errors with their samples.

#### Scenario: Go to error

- **WHEN** the user chooses an error from the list
- **THEN** the view centers on its interval

### Requirement: Measurement

Glossa SHALL show time and frequency between two cursors with a resolution no finer than the sample rate.

#### Scenario: Measure a period

- **WHEN** cursors are placed one period apart at 1 MHz
- **THEN** the time appears with its 1 microsecond resolution

### Requirement: Incomplete capture

Glossa MUST show the end of the data and the reason for an incomplete capture.

#### Scenario: Overflow

- **WHEN** the analyzer stopped early
- **THEN** the view ends there with the warning
