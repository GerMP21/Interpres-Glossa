# Spec Delta

## ADDED Requirements

### Requirement: Absence of errors as evidence

The daemon MUST use the absence of framing errors as evidence of a speed only if the bridge is known to count them.

#### Scenario: Binary data without a reliable counter

- **WHEN** binary data arrives at several speeds through a bridge whose counters are not known to work
- **THEN** no speed is chosen because of its zero errors

#### Scenario: Text without a reliable counter

- **WHEN** readable text arrives at one speed through the same bridge
- **THEN** that speed can still be chosen because of the text
