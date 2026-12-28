# Spec Delta

## ADDED Requirements

### Requirement: Several buses of one kind

The daemon SHALL give each I2C bus of a bridge an identifier that comes from the bridge, and MUST NOT make it depend on the order of appearance or on the number that the kernel gave.

#### Scenario: Second I2C bus

- **WHEN** a bridge with two I2C buses is connected twice, and the kernel numbers them in another order
- **THEN** each bus has the same identifier both times
