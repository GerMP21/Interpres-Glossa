# Spec Delta

## Purpose

Controls and records every operation that modifies a circuit, applying the same rules to all clients.

## ADDED Requirements

### Requirement: Write authorization

The daemon MUST require authorization before each client's first write in a session.

#### Scenario: Authorization denied

- **WHEN** the user declines the confirmation
- **THEN** the operation fails with a permission error and does not reach the bus

#### Scenario: Second write

- **WHEN** the same client writes again in the same session
- **THEN** no new confirmation is requested

### Requirement: Declared voltage

The daemon MUST require the target voltage before enabling an output and SHALL warn if the bridge can measure it and it does not match.

#### Scenario: Missing voltage

- **WHEN** a write is attempted without declaring 3.3 V or 5 V
- **THEN** it is rejected with instructions for declaring it

### Requirement: Write log

Every write SHALL be recorded in `escrituras.log` with time, client, bus, data and result.

#### Scenario: Failed write

- **WHEN** the device answers with a NACK
- **THEN** the attempt is logged with its error

### Requirement: No log deletion

The API MUST NOT offer any operation to delete or edit the write log.

#### Scenario: Deletion request

- **WHEN** a client tries to call a delete operation
- **THEN** the API responds that it does not exist
