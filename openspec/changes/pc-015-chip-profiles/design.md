# Design

## Context

The BME280 starts asleep and stores calibration coefficients. The BMP280 uses the same addresses but has no humidity.

## Goals / Non-Goals

**Goals:**

- Adding a chip does not require changing the daemon.

**Non-Goals:**

- Covering many chips or loading third-party code.

## Decisions

### Data for description, Rust for calculation

Identity and registers are data; compensation is a pure function. A formula language would add complexity for one chip.

### Forced mode for one measurement

It takes one sample and sleeps again instead of leaving the sensor running.

## Risks / Trade-offs

- [BMP280s sold as BME280s] → The identifier separates them and the message says so.
