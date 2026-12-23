# Design

## Context

The specification proposes reusing sigrok decoders while the research defers them. Here they are used only for the logic analyzer; CAN, J1939 and Modbus keep their own decoders.

## Goals / Non-Goals

**Goals:**

- Reproducible decoding from the saved file.

**Non-Goals:**

- Other protocols or writing new sigrok decoders.

## Decisions

### `sigrok-cli` with sample-numbered annotations

It avoids embedding Python in the daemon and keeps the isolation of `pc-306`.

### Separate result with parameters

Save protocol, channels, options and sigrok version next to the annotations.

### Rate warning at fewer than four samples per clock cycle

Conservative proposed limit; it warns but does not block.

## Risks / Trade-offs

- [Different sigrok versions change text] → Test structured fields and normalize them to our own types.
