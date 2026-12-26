# Spec Delta

## Purpose

Shows a radio spectrum and its history on screen, so that a technician sees activity and interference with the limits of the measurement in sight.

## ADDED Requirements

### Requirement: Choose what to look at

Glossa SHALL offer ready ranges for FM radio, 315, 433 and 915 MHz and a range written by the user, and SHALL offer only those that the tuner reaches.

#### Scenario: Ready range

- **WHEN** the user chooses 433 MHz and starts
- **THEN** the capture starts without writing any number

#### Scenario: Out of reach

- **WHEN** a ready range is outside the range of the tuner
- **THEN** it cannot be chosen, and the screen says why

### Requirement: Current level, maximum and history

Glossa SHALL show the current level and the maximum of each frequency, and a waterfall with the last sweeps, while the capture continues.

#### Scenario: Short signal

- **WHEN** a remote is pressed for a moment and a sweep receives it
- **THEN** it stays visible in the maximum and in the waterfall after it ends

#### Scenario: Read a frequency

- **WHEN** the user touches a point of the chart or moves to it with the keyboard
- **THEN** its frequency, its level and its maximum are shown as text

### Requirement: Limits in sight

Glossa MUST show next to the chart that the levels are relative and not calibrated, MUST mark possible products of the receiver, and MUST show the sweeps that it lost.

#### Scenario: Marked peak

- **WHEN** a frequency can be a product of the receiver
- **THEN** the chart marks it with a shape and text, and not only with a color

### Requirement: Usable without seeing the chart

Glossa SHALL list the strongest frequencies as text that a screen reader can read.

#### Scenario: Screen reader

- **WHEN** a person uses the screen with a screen reader
- **THEN** they can start and stop a capture and hear the strongest frequencies with their marks

### Requirement: Bounded use

Glossa MUST keep a bounded number of sweeps in memory, and MUST remain usable during the longest allowed capture.

#### Scenario: Long capture

- **WHEN** a capture lasts as long as is allowed
- **THEN** the oldest sweeps leave the screen but stay in the file, and the window answers to the user
