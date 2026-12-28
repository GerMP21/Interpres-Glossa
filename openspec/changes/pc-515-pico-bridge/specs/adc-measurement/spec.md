# Spec Delta

## ADDED Requirements

### Requirement: Channels of the circuit

The daemon SHALL offer only the ADC channels that reach a pin of the bridge, and MUST NOT offer the ones that measure the bridge itself.

#### Scenario: Supply of the board

- **WHEN** the kernel also gives the supply and the temperature of the bridge
- **THEN** they are not in the list of channels, and asking for one is rejected
