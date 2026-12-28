# Spec Delta

## Purpose

Lets a user turn on, change and turn off the PWM signals of a bridge, always knowing which ones are on.

## ADDED Requirements

### Requirement: Deliberate signal

Changing a value on the screen MUST NOT change the signal until the user applies it.

#### Scenario: Move a control

- **WHEN** the user moves the control of the pulse while the signal is on
- **THEN** the signal does not change until they press apply, and the difference is visible

### Requirement: Signals that are on

Glossa MUST keep a notice visible while a signal is on, on every page, with a way to turn off all of them at once.

#### Scenario: Another page

- **WHEN** a signal is on and the user goes to another page
- **THEN** the notice and its button stay
