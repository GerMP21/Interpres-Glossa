# Spec Delta

## Purpose

States under which license each part of the project is received, and keeps the permissive parts free of copyleft code and separate from the GPL programs that they use.

## ADDED Requirements

### Requirement: One license for our own work

Everything written for this project outside `kernel/`, `docs/session-format/` and `tests/data/` SHALL be offered under MIT OR Apache-2.0, and every file MUST state its license in a form that a tool can read.

#### Scenario: A manufacturer reads a file

- **WHEN** somebody opens any source file of the daemon, Glossa, the CLI or a library
- **THEN** it says MIT OR Apache-2.0, and both texts are at the root of the repository

#### Scenario: A file without a license

- **WHEN** a file is added without stating its license
- **THEN** the project check fails and names it

### Requirement: Work of others keeps its license

The project MUST NOT change the license or the notices of code that somebody else wrote, nor of changes made on top of it.

#### Scenario: The CH347 driver

- **WHEN** the driver and our patches are received
- **THEN** they are GPL-2.0-only and name their author

### Requirement: No copyleft dependency in the programs

The programs and libraries MUST NOT include a dependency that is only available under the GPL, the LGPL or the AGPL. System libraries that are linked dynamically, such as GTK, are permitted.

#### Scenario: A GPL crate is added

- **WHEN** a change adds a dependency that is only available under the GPL
- **THEN** the project check fails and names it and its license

### Requirement: sigrok is a separate program

Interpres SHALL use sigrok only by running its program, with arguments and pipes. It MUST NOT link it, contain it or run its decoders in its own process, and everything except capturing with a logic analyzer MUST work without it.

#### Scenario: sigrok is not installed

- **WHEN** the user asks for a capture without sigrok installed
- **THEN** the error says what is missing, and saved captures can still be opened and decoded

#### Scenario: Something links sigrok

- **WHEN** a change makes the daemon depend on a sigrok library
- **THEN** the project check fails

### Requirement: Independent libraries

The decoders and the client library MUST NOT depend on any other part of this project, not even on each other.

#### Scenario: A library uses a shared crate

- **WHEN** a change makes the decoders depend on another crate of the project
- **THEN** the project check fails and names it

### Requirement: Origin of what is not ours

Each module that uses data or a format defined by somebody else SHALL have its source recorded, and the record MUST say when the source was the code of a GPL program and what was taken from it.

#### Scenario: A limit read in a kernel driver

- **WHEN** somebody looks for the origin of a bridge's limit
- **THEN** the record names the driver, and says that it is a fact about that driver

### Requirement: Visible license

Glossa SHALL show the license of the programs and libraries in its settings and in its About dialog, in every language that it supports.

#### Scenario: About dialog

- **WHEN** the user opens About
- **THEN** it says MIT OR Apache-2.0 and shows or links both texts
