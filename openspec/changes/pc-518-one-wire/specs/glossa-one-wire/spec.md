# Spec Delta

## Purpose

Shows the 1-Wire devices of a bridge and their temperatures, and makes clear that looking for them and measuring sends commands to the bus.

## ADDED Requirements

### Requirement: Devices and temperatures

Glossa SHALL show each device with its number, its family and its last temperature with the time of its measurement.

#### Scenario: Old value

- **WHEN** a thermometer stops answering after a good measurement
- **THEN** the last value stays with its time, and the failure is shown next to it

### Requirement: Bus that is off

Glossa SHALL explain how to turn on 1-Wire when the bridge has it and it is off.

#### Scenario: Pin as GPIO

- **WHEN** the 1-Wire bus of the board is off
- **THEN** the page says who can turn it on, and that its pin stops being GPIO
