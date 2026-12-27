# Spec Delta

## Purpose

Receives what Meshtastic nodes measure through a board connected by USB, without asking it to transmit, and saves only the nodes that the user chooses.

## ADDED Requirements

### Requirement: Nothing sent by radio

The system MUST NOT ask the board to send a message by radio, and MUST NOT contain a way to do it.

#### Scenario: Every order to the board

- **WHEN** all the orders that the system can give to the board are listed
- **THEN** they only ask for its state or keep the connection, and none carries a message for the mesh

### Requirement: Board that transmits by itself

The system MUST show whether the board can transmit by itself, and MUST NOT describe the reception as silent unless the board says that its transmission is off.

#### Scenario: Usual settings

- **WHEN** the transmission of the board is on
- **THEN** the user is told that it takes part in the mesh, and how to turn it off with the application of Meshtastic

### Requirement: Settings are not changed

The system MUST NOT change the settings, the keys or the firmware of the board.

#### Scenario: Region missing

- **WHEN** the board has no region
- **THEN** the system says so and what to do, and changes nothing

### Requirement: Off by default

The system SHALL keep the reception behind the flag `lora_sensors`, off unless the configuration turns it on.

#### Scenario: Flag off

- **WHEN** reception is requested with the flag off
- **THEN** it is rejected with the name of the flag, and the port is not opened

### Requirement: Known board

The system SHALL recognize the board by its answer, and MUST NOT send anything to a serial port that the user did not choose for this.

#### Scenario: Another device

- **WHEN** the chosen port belongs to something that is not a Meshtastic board
- **THEN** the result says that it did not answer as one, and the port is released

### Requirement: Telemetry of the nodes

The system SHALL deliver the measurements of each node with their unit, their time and the signal with which they arrived, and MUST say when the message came through another node.

#### Scenario: Temperature of a node

- **WHEN** a node with a BME280 sends its telemetry
- **THEN** its temperature, humidity and pressure appear next to its name and identifier

#### Scenario: Repeated by another node

- **WHEN** a message arrives through another node
- **THEN** its signal is shown as that of the last node, and not of the sensor

### Requirement: Save only chosen nodes

The system MUST save only the telemetry of the nodes that the user chose, and MUST NOT write the identifier or the values of any other to the session, the report or the logs.

#### Scenario: Node of somebody else

- **WHEN** a node that was not chosen sends its telemetry
- **THEN** it is shown live, and the session has only how many messages were not saved

### Requirement: Private content

The system MUST discard messages between people, positions and keys before they reach the daemon, and MUST NOT show or save them.

#### Scenario: Text message

- **WHEN** the board gives a text message or a position
- **THEN** it is counted as other traffic, without its content or its author

#### Scenario: Keys of the board

- **WHEN** the board gives its settings, which include keys
- **THEN** only the firmware, the region, the frequency settings, the role and the state of the transmission leave the program that reads it

### Requirement: No claim about a silent node

The system MUST say when a node was last heard, and MUST NOT say that it is off or faulty.

#### Scenario: Node that is not heard

- **WHEN** a chosen node sends nothing during the reception
- **THEN** the result says that it was not heard, and that the usual interval is 30 minutes

### Requirement: Incomplete lora reception

The system MUST keep what was saved when a reception ends early, mark it as incomplete and say why. It MUST NOT start it again by itself.

#### Scenario: Board disconnected

- **WHEN** the board is disconnected
- **THEN** what was saved is kept, the reception is marked incomplete, and no process of it stays alive

### Requirement: File of the nodes

The system SHALL save the telemetry of the chosen nodes in the session in a file with a published format, and SHALL include it in the report.

#### Scenario: Read it without Interpres

- **WHEN** a person follows the published format
- **THEN** they get the same values as Interpres
