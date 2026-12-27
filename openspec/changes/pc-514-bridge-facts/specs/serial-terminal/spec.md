# Spec Delta

## MODIFIED Requirements

### Requirement: Reception errors

The daemon SHALL report framing, parity and overrun errors when the driver exposes them, and MUST state when it does not. It MUST NOT present a count of zero as the absence of errors unless the bridge is known to count them.

#### Scenario: Driver without counters

- **WHEN** the cable does not expose errors
- **THEN** the session marks reception errors as unavailable

#### Scenario: Counters that are not known to work

- **WHEN** the driver gives counters that stay at zero, and nothing confirms that the bridge fills them
- **THEN** the session, the CLI and Glossa say that reception errors are unavailable

#### Scenario: Unconfirmed counter that counts

- **WHEN** one of those counters increases
- **THEN** the errors are shown, and reception errors are still not presented as complete
