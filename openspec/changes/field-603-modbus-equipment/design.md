# Design

## Context

Active reading sends requests. Germán allowed it with functions 01 to 04, after ten seconds of listening and an explicit confirmation, which do not change here.

## Goals / Non-Goals

**Goals:**

- The values match those on the equipment's own display.

**Non-Goals:**

- Writing registers, changing its settings or reading while its controller works.

## Decisions

### Listening and reading on different occasions

On a network with a controller, only listening. Reading is done with the device alone and the owner's permission.

### Begin with own or low-risk equipment

An energy meter or an inverter, before a dairy or a pump.

### Mains voltage is out of reach

Only the RS-485 terminals are touched. If they are next to mains voltage, a qualified person connects them.

## Risks / Trade-offs

- [Requests disturb a controller that was silent] → Ask, look for it and listen for longer than the minimum before reading.
