# Spec Delta

## Purpose

Installs, upgrades and removes Interpres predictably on Arch and CachyOS, with minimum privileges and without losing sessions.

## ADDED Requirements

### Requirement: Separate packages

The system SHALL provide `interpres`, CLI, `glossa` and CH347 module packages, and the daemon MUST NOT depend on the others.

#### Scenario: Server without graphics

- **WHEN** only daemon and CLI are installed
- **THEN** they work without installing GTK

### Requirement: Clean installation

After installing, the service SHALL start with its own user, permissions and flags without manual edits.

#### Scenario: First start

- **WHEN** packages are installed in a clean system and the service is started
- **THEN** the CLI shows capabilities without errors

### Requirement: Minimum privileges

The service MUST run without home access, with a read-only system and only `CAP_NET_ADMIN`.

#### Scenario: Home access

- **WHEN** the daemon process tries to read a user's home
- **THEN** the system denies it

### Requirement: Sessions preserved

Upgrading or removing packages MUST NOT delete sessions or modified configuration.

#### Scenario: Removal

- **WHEN** the user removes the packages
- **THEN** `/var/lib/interpres/sessions` remains and its location is shown

### Requirement: Safe defaults

`can_listen`, `modbus_read`, `ch347` and `net_api` MUST be off in a new installation.

#### Scenario: Capabilities

- **WHEN** flags are queried after installing
- **THEN** all four appear off
