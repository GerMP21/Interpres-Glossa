# Spec Delta

## Purpose

Reads, controls and observes USB bridge GPIO lines, with outputs that become active only after explicit authorization.

## ADDED Requirements

### Requirement: Watch edges

The daemon SHALL deliver the edges of the requested lines in the order that the bridge gave, each with its line and direction, and SHALL record them in the session.

#### Scenario: Button

- **WHEN** a client watches both edges of a line and it goes high and then low
- **THEN** it receives one rising and one falling edge, and the session has the same two

#### Scenario: Output of the same client

- **WHEN** a client asks to watch a line that it keeps as an output
- **THEN** the request is rejected and the output does not change

### Requirement: Losses of edges

The system MUST show separately the edges that Linux dropped, how many times the bridge lost some, and the ones that a slow client did not receive.

#### Scenario: Linux without room

- **WHEN** the edges arrive faster than the daemon takes them and Linux drops 20
- **THEN** the record shows 20 lost edges of that line at that point

#### Scenario: Board without room

- **WHEN** the board says that it lost some
- **THEN** the result says how many times it happened, and that the number of edges is not known

### Requirement: Last edges

The system MUST say that the last edges of a recording may be missing without notice if the bridge only reports its losses with the next edge.

#### Scenario: Quiet line after a burst

- **WHEN** a recording ends
- **THEN** its result has that notice, and does not claim that nothing was lost

### Requirement: Bridge that hides its losses

The daemon MUST reject watching edges if the bridge cannot say that it lost some.

#### Scenario: Older module

- **WHEN** the module of the board has no counter of lost edges
- **THEN** the request is rejected, saying that a newer module is needed

### Requirement: Time of an edge

The system MUST present the time of each edge as its arrival at the computer, and MUST NOT calculate a frequency or a pulse width from it.

#### Scenario: Two close edges

- **WHEN** two edges arrive in the same USB message
- **THEN** their order is right, their times are shown as arrivals, and no duration is given
