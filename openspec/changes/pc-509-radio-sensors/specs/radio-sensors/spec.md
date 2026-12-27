# Spec Delta

## Purpose

Receives what known radio sensors measure, with a receiver that never transmits. It saves only the sensors that the user chooses, and never claims more than each message proves.

## ADDED Requirements

### Requirement: Only reception

The system MUST only receive, and MUST NOT offer any way to transmit, to repeat a message or to put voltage on the antenna connector.

#### Scenario: Antenna voltage

- **WHEN** a client asks for sensors with any combination of the available options
- **THEN** the receiver is never told to power its antenna

### Requirement: Off by default

The system SHALL keep the reception of sensors behind the flag `radio_sensors`, off unless the configuration turns it on.

#### Scenario: Flag off

- **WHEN** reception is requested with the flag off
- **THEN** it is rejected with the name of the flag, and the receiver is not opened

### Requirement: Live sensors

The system SHALL deliver each message of a known sensor while the reception continues, with its time, model, identifier, channel, values and units.

#### Scenario: Thermometer

- **WHEN** a known thermometer transmits 21.2 °C and 40 % of humidity
- **THEN** both values appear with their unit, next to its model and its identifier

#### Scenario: Value that the sensor does not send

- **WHEN** a message has no battery state
- **THEN** the battery is shown as not reported, and not as good nor bad

### Requirement: Save only what was chosen

The system MUST save only the messages of the sensors that the user chose, and MUST NOT write the identifier or the values of any other to the session, the report or the logs.

#### Scenario: Neighbor

- **WHEN** a sensor that was not chosen transmits during a reception
- **THEN** it is shown live, and the session has only how many messages were not saved

#### Scenario: Chosen sensor

- **WHEN** the user chooses a sensor
- **THEN** its messages are saved from that moment, and the ones before are not

#### Scenario: Remote client

- **WHEN** another computer looks through the network API
- **THEN** it receives only the chosen sensors

### Requirement: Remotes and keys

The system MUST NOT show or save the code of a remote control, a car key, an alarm or a gate. It SHALL say only that one was heard, with its time and level.

#### Scenario: Gate remote

- **WHEN** a message without any known measurement arrives
- **THEN** it is shown as a device that is not a sensor, without its code, its identifier or its button

### Requirement: Integrity of each message

The system SHALL say which check each message passed, and MUST mark as unverified the ones that have none.

#### Scenario: Message with a checksum

- **WHEN** a message says that its checksum was verified
- **THEN** its detail names that check

#### Scenario: Message without a check

- **WHEN** a message has no check
- **THEN** its values are marked as unverified on screen, in the terminal, in the file and in the report

### Requirement: Identity is not proven

The system MUST say that the identifier of a sensor can be repeated and can change with its battery, and MUST NOT present a value as coming from a certain place or owner.

#### Scenario: New identifier

- **WHEN** a chosen sensor is not heard any more and a new one of the same model appears
- **THEN** the new one is offered to the user, and is not saved as if it were the first

### Requirement: No claim of silence

The system MUST say that a sensor was not heard, and MUST NOT say that it is off or faulty.

#### Scenario: Nothing arrives

- **WHEN** the time ends without messages
- **THEN** the result says that none was heard, the frequency that was listened to, and that many sensors transmit only every few minutes

### Requirement: Range and receiver

The system MUST reject a frequency outside the known range of the tuner, more than one receiver, and a receiver that is already measuring a spectrum.

#### Scenario: Spectrum in progress

- **WHEN** sensors are requested while a spectrum is being measured
- **THEN** it is rejected as busy with the reason, and the spectrum continues

### Requirement: Configuration of others

The system MUST ignore any configuration file that `rtl_433` has in the computer, and MUST NOT let it open network ports or send data anywhere.

#### Scenario: Configuration in the computer

- **WHEN** the computer has a configuration of `rtl_433` that sends messages to a server
- **THEN** a reception by Interpres sends nothing

### Requirement: Incomplete reception

The system MUST keep what was saved when a reception ends early, mark it as incomplete and say why. It MUST NOT start it again by itself.

#### Scenario: Receiver disconnected

- **WHEN** the receiver is disconnected during a reception
- **THEN** the saved messages are kept, the reception is marked incomplete, and no process of it stays alive

#### Scenario: Message that is not understood

- **WHEN** the program gives a line that is not in the expected form
- **THEN** the line is discarded and counted, and no value is made from it

### Requirement: Sensor file

The system SHALL save the messages of the chosen sensors in the session in a file with a published format.

#### Scenario: Read it without Interpres

- **WHEN** a person follows the published format
- **THEN** they get the same values and marks as Interpres

#### Scenario: Report

- **WHEN** a report is made from that session
- **THEN** it has the chosen sensors, their first, last, lowest and highest values, and the limits of the reception
