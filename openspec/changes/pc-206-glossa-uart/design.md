# Design

## Context

The phone keyboard hides half the screen and lacks keys such as Ctrl. The data is untrusted because it comes from the analyzed equipment.

## Goals / Non-Goals

**Goals:**

- Reach a router console by touch.

**Non-Goals:**

- A complete terminal emulator.

## Decisions

### Text with simple color, no emulation

Supports basic colors and shows the remaining sequences. A full emulator would increase risk and is unnecessary for logs.

### Special key row

Ctrl-C, Tab, Esc and arrows are always above the keyboard.

### Electrical level before transmitting

The screen asks for TTL or RS-232 when enabling input, not when only listening.

### Both views come from the same bytes

What arrived is kept once, up to 50,000 rows. Changing the view writes it again from the beginning, so neither has bytes that the other lacks.

### Backgrounds and hidden text are not applied

They could make text invisible. The sequence is shown instead.

### Marks are not part of the text

Screen 6 asks for time marks. They come from the time that the daemon gives to each block, so a line has the time of the block with its first byte. They have their own style and are never mixed with what arrived.

## Risks / Trade-offs

- [The keyboard covers the last line] → Test with a reduced height and keep the end visible.
