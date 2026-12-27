# Spec Delta

## MODIFIED Requirements

### Requirement: Prior listening

On a serial line, the daemon MUST listen before the first request and refuse to transmit if it detects another master. Reading over the network has no shared line to listen to, and follows `modbus-tcp-reading`.

#### Scenario: Active PLC

- **WHEN** valid requests are heard during prior listening
- **THEN** active reading is refused and passive listening is suggested

#### Scenario: Skip the listening

- **WHEN** a client asks to read a serial line without listening, or for less than 10 seconds
- **THEN** it is rejected and no byte is transmitted
