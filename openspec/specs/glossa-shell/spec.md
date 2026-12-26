# glossa-shell Specification

## Purpose
Provides the graphical application's adaptive frame, its connection to Interpres and consistent presentation of state and errors.

## Requirements

### Requirement: Adaptive layout

Glossa SHALL show one column at phone width and two panes at laptop width, without losing the current selection.

#### Scenario: Resize

- **WHEN** the window shrinks from 1200 to 360 pixels with an item open
- **THEN** the item stays open and everything remains reachable

### Requirement: Touch use

Every action SHALL be possible by touch without a physical keyboard.

#### Scenario: Phone width

- **WHEN** the user navigates at 360 pixels using only the pointer
- **THEN** every shell control is reachable and nothing requires hover or a shortcut

### Requirement: Daemon state

Glossa SHALL show whether the daemon is unavailable, incompatible or connected, and SHALL reconnect by itself.

#### Scenario: Daemon restarts

- **WHEN** the daemon stops and returns
- **THEN** Glossa shows the interruption and refreshes its state without restarting

### Requirement: Clear errors

Every error SHALL show what failed, on which bus and what to do, with technical detail one tap away.

#### Scenario: Permission error

- **WHEN** the daemon denies an operation
- **THEN** the message names the bus and action, and expanding it shows the code

### Requirement: Languages

Glossa SHALL be available in English and Spanish according to the system language.

#### Scenario: Spanish system

- **WHEN** Glossa starts with a Spanish locale
- **THEN** the interface appears in Spanish

### Requirement: Bus settings

Glossa SHALL show the settings of an open bus in a bottom sheet at phone width and in a side panel at laptop width, and MUST keep their values when the width changes.

#### Scenario: Laptop

- **WHEN** a serial port is open at 1200 pixels
- **THEN** speed, format and voltage are in a panel beside the content

#### Scenario: Phone

- **WHEN** the same port is open at 360 pixels
- **THEN** a bar at the bottom summarizes the settings, and a tap opens them in a sheet

#### Scenario: Settings in use

- **WHEN** the bus is being captured
- **THEN** the settings that cannot change are visible but disabled, with the reason
