# Spec Delta

## Purpose

Measures and records the level of a range of radio frequencies with a receiver that never transmits, without claiming more than the receiver can know.

## ADDED Requirements

### Requirement: Only reception

The system MUST only receive, and MUST NOT offer any way to transmit or to put voltage on the antenna connector.

#### Scenario: Antenna voltage

- **WHEN** a client asks for a spectrum with any combination of the available options
- **THEN** the receiver is never told to power its antenna

### Requirement: Off by default

The system SHALL keep the radio spectrum behind the flag `radio_spectrum`, off unless the configuration turns it on.

#### Scenario: Flag off

- **WHEN** a spectrum is requested with the flag off
- **THEN** it is rejected with the name of the flag, and the receiver is not opened

### Requirement: Recognized receivers

The system MUST use only receivers of its list, and MUST reject a request while more than one is connected, because it cannot be sure which one would answer.

#### Scenario: Another USB device

- **WHEN** a USB device that is not in the list is connected
- **THEN** it is not shown as a receiver, and the daemon has no permission to open it

#### Scenario: Two receivers

- **WHEN** a spectrum is requested with two receivers connected
- **THEN** it is rejected and the user is told to leave only one

### Requirement: Description of the receiver

The system SHALL show the tuner of the receiver, its range of frequencies and its gains.

#### Scenario: Known tuner

- **WHEN** the user asks for the description of a receiver with an FC0013
- **THEN** its name, its range and its list of gains are shown

#### Scenario: Unknown tuner

- **WHEN** the tuner is not one whose range is known
- **THEN** its range is shown as unknown, and every spectrum made with it says so

### Requirement: Range of the tuner

The system MUST reject a range of frequencies that is not completely inside the known range of the tuner, before measuring.

#### Scenario: Out of range

- **WHEN** 1500 to 1502 MHz is requested with a tuner that ends at 1100 MHz
- **THEN** it is rejected with the range that the tuner has, and no level is shown

### Requirement: Spectrum capture

The system SHALL measure the level of the requested range, with the requested detail and gain and for the requested time, and SHALL deliver each sweep while the capture continues.

#### Scenario: Narrow range

- **WHEN** 433 to 435 MHz is captured for 10 seconds
- **THEN** sweeps arrive during the capture, each with its time, its frequencies and its levels

#### Scenario: Limits

- **WHEN** the width, the detail or the duration is over the published limits
- **THEN** it is rejected with the limit that it exceeds

### Requirement: Relative levels

The system MUST present levels as relative decibels that are not calibrated, and MUST NOT call them dBm nor compare captures made with different gains as if they were equal.

#### Scenario: Show a level

- **WHEN** a level is shown on screen, in the terminal, in the file or in the report
- **THEN** it is in dB and says that it is relative and not calibrated

#### Scenario: Automatic gain

- **WHEN** a capture used automatic gain
- **THEN** its result says that its levels cannot be compared with those of another capture

### Requirement: What the receiver itself produces

The system MUST mark the frequencies where the receiver usually produces a false peak, and MUST NOT list them as signals without that mark. The first sweep, made while the receiver settles, MUST be recorded and MUST NOT count for the maximum.

#### Scenario: Peak at the center

- **WHEN** 433 to 435 MHz is captured with one tuning and there is a constant peak at 434 MHz
- **THEN** it is shown as a possible product of the receiver, with how to check it: capture again with a shifted range

#### Scenario: First sweep

- **WHEN** a capture ends
- **THEN** its maximum does not include the first sweep

### Requirement: No claim of silence

The system MUST say that a sweep does not listen to every frequency all the time, and MUST NOT say that nothing transmits.

#### Scenario: Nothing seen

- **WHEN** no level stands out during a capture
- **THEN** the result says that no signal was observed, and that a short one can be missed

### Requirement: Incomplete capture

The system MUST keep the complete sweeps of a capture that ends early, mark it as incomplete, and say why. It MUST NOT start it again by itself.

#### Scenario: Receiver disconnected

- **WHEN** the receiver is disconnected during a capture
- **THEN** the sweeps that arrived are kept, the cut one is discarded and counted, and the capture is marked incomplete

#### Scenario: The program does not answer

- **WHEN** no sweep arrives in the expected time
- **THEN** the capture ends with an error, no process of it stays alive, and the other buses continue

#### Scenario: Stopped by the user

- **WHEN** the user stops a capture
- **THEN** it ends within 3 seconds, the receiver is free, and what arrived is kept

### Requirement: Receiver in use

The system MUST say why a receiver cannot be opened and what to do, and MUST NOT stop other programs nor unload drivers.

#### Scenario: Another program

- **WHEN** another program is using the receiver
- **THEN** the error says that it is in use and to close the other program

#### Scenario: Driver of digital television

- **WHEN** the driver of digital television has the receiver
- **THEN** the error names that driver and how to free the receiver

### Requirement: Spectrum file

The system SHALL save each capture in the session in a text file with a published format, with the time, the frequencies and the levels of every sweep, and SHALL record the tuner, the gain, and the name and SHA-256 of the program that measured, which does not say its version.

#### Scenario: Read it without Interpres

- **WHEN** a person follows the published format to read the file
- **THEN** they get the same levels as Interpres

#### Scenario: Report

- **WHEN** a report is made from a session with a spectrum
- **THEN** it includes the range, the tuner, the gain, the strongest frequencies with their marks, and the limits of the measurement
