# Spec Delta

## Purpose

Shows which radio sensors are heard and what they measure, and lets the user choose which ones to save, so that the sensors of others are not kept by accident.

## ADDED Requirements

### Requirement: Choose the band

Glossa SHALL offer ready bands of 433 and 915 MHz and a frequency written by the user, and SHALL offer only those that the tuner reaches.

#### Scenario: Ready band

- **WHEN** the user chooses 433 MHz and starts
- **THEN** the reception starts without writing any number

### Requirement: List of sensors

Glossa SHALL show one row for each sensor, with its last values, how long ago they arrived and its marks, and MUST NOT add a row for each message.

#### Scenario: Second message

- **WHEN** a sensor that is already in the list transmits again
- **THEN** its row changes its values and its time

### Requirement: Saving is a choice

Every sensor SHALL start as not saved, and Glossa SHALL show with text which ones are being saved.

#### Scenario: Start saving

- **WHEN** the user turns on saving for a sensor
- **THEN** its row says that it is saved, and the others still say that they are not

### Requirement: Bounded use

Glossa MUST keep a bounded number of sensors in memory, and MUST say when it removes the ones that were heard the longest ago.

#### Scenario: Many sensors

- **WHEN** more sensors than the limit are heard
- **THEN** the chosen ones stay, the oldest of the rest leave, and the screen says it

### Requirement: Usable without seeing

Glossa SHALL give each row a name that a screen reader can read, with the model, the values, the marks and whether it is saved.

#### Scenario: Screen reader

- **WHEN** a person uses the screen with a screen reader
- **THEN** they can start, choose a sensor and hear its values and marks
