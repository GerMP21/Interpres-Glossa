# Spec Delta

## Purpose

Captures digital signals with supported USB analyzers and saves only actual samples in sigrok format.

## ADDED Requirements

### Requirement: Analyzer inside a bridge

The daemon SHALL offer the analyzer of a bridge as one more of its buses, and SHALL allow a capture while the other buses work.

#### Scenario: See its own I2C

- **WHEN** a client captures channels 4 and 5 while another one reads a sensor in the I2C bus of the same board
- **THEN** both end well, and the capture has the message

### Requirement: Real rates

The daemon MUST offer only the rates that the analyzer makes exactly, and only the number of samples that fits with the chosen channels.

#### Scenario: Rate that would be rounded

- **WHEN** 30 MHz is requested from an analyzer whose clock of 100 MHz can only be divided by integers
- **THEN** it is rejected before anything starts, with the closest rates

#### Scenario: Too long

- **WHEN** 200,000 samples of channels 0 to 15 are requested from the Pico board
- **THEN** it is rejected with its limit of 110,880

### Requirement: Trigger

The daemon SHALL start a capture when every chosen channel has its chosen level, with the requested part from before, if the analyzer can do it.

#### Scenario: Start of a message

- **WHEN** a capture waits for channel 4 to be low with 10% from before, and later the line goes low
- **THEN** the capture has the moment when it went low, with samples from before it

#### Scenario: Condition that is already true

- **WHEN** the channel already has that level
- **THEN** the capture starts at once, and the documentation says that it is a level and not an edge

#### Scenario: Analyzer without triggers

- **WHEN** a trigger is requested from an FX2
- **THEN** it is rejected before anything starts

### Requirement: Limit of time

Every capture MUST have a limit of time, and one with a trigger MUST also have a limit of waiting that the user can choose.

#### Scenario: Trigger that never comes

- **WHEN** the wait ends without any sample
- **THEN** the result says that nothing arrived, that the condition may not have happened or the analyzer may have failed, and no file is kept

#### Scenario: Stop waiting

- **WHEN** the user stops a capture that waits
- **THEN** it ends at once and the analyzer can be used again
