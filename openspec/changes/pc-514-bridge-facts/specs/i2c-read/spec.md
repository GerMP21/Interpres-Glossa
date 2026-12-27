# Spec Delta

## ADDED Requirements

### Requirement: Clock of the bridge

The daemon SHALL accept only the clock that the bus has at that moment, and SHALL say that clock when it rejects another one. It MUST NOT present a clock that it does not know.

#### Scenario: Variable clock

- **WHEN** a bridge from 50 kHz to 1 MHz is at 100 kHz, and a read asks for 400 kHz
- **THEN** it is rejected with the current clock and the range, and nothing is sent

#### Scenario: Unknown clock

- **WHEN** the kernel does not say the clock of such a bridge
- **THEN** the session has no clock for that bus, and a read that does not ask for one still works
