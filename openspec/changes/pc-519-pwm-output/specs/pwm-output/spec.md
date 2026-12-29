# Spec Delta

## Purpose

Makes repeating signals in the channels of a USB bridge, only with explicit authorization and only while a client is responsible for them.

## ADDED Requirements

### Requirement: Authorized signal

The daemon MUST require authorization and a declared voltage before turning on or changing a signal, and MUST record it before it is sent.

#### Scenario: Servo

- **WHEN** an authorized client asks for a pulse of 1.5 ms every 20 ms
- **THEN** the signal starts, and the session has what was asked and what the board makes

### Requirement: Real values first

The system SHALL show the period and the pulse that the bridge will make before asking for confirmation, and MUST NOT present them as measured.

#### Scenario: Rounded period

- **WHEN** 20 ms with a pulse of 1.5 ms are requested from the Pico board
- **THEN** the confirmation shows 19.99996 ms and 1.49978 ms, and nothing was sent to the pin yet

### Requirement: End of the signal

The daemon MUST stop a signal by releasing its channel when the client asks for it, releases the bus, disconnects or fails, and when the service stops.

#### Scenario: Client dies

- **WHEN** the program that asked for a signal is killed
- **THEN** the signal stops and the pin is an input again

#### Scenario: Service dies

- **WHEN** the daemon is killed while a signal is on
- **THEN** the kernel stops it, without needing the daemon to start again

### Requirement: Only with a safe kernel

The daemon MUST NOT offer PWM if the kernel does not stop the signal by itself when the program ends.

#### Scenario: Older kernel or module

- **WHEN** the bridge has PWM but the kernel gives no device node for it
- **THEN** it is not offered, and the limits of the bridge say which versions are needed

### Requirement: Limits of the channels

The daemon SHALL reject a period or a pulse that the bridge cannot make, and SHALL explain which other channel prevents a period.

#### Scenario: Channels with one counter

- **WHEN** channel 0 is on with 20 ms and 1 ms is requested for channel 1, which has the same counter
- **THEN** it is rejected naming channel 0, whose signal does not change

#### Scenario: Pulse longer than the period

- **WHEN** a pulse longer than its period is requested
- **THEN** it is rejected before anything is sent

### Requirement: Sleep warning

The system MUST warn, before turning on the first signal, that it goes on while the computer sleeps.

#### Scenario: Confirmation

- **WHEN** a user is asked to confirm a signal
- **THEN** that warning is in the same text
