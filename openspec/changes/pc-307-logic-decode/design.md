# Design

## Context

An earlier version of this change used sigrok's decoders. They are GPL, so they could never be in a permissive crate, and the PRD now reserves them for rare protocols, only inside Interpres and after the MVP. sigrok still captures (`pc-306`).

## Goals / Non-Goals

**Goals:**

- The same samples always give the same result, without sigrok installed.
- A decoder receives samples and knows nothing about files, so that firmware can use it.

**Non-Goals:**

- Other protocols, analog signals or sigrok's decoders.

## Decisions

### Written only from specifications

The sources are NXP's I2C specification, the four SPI modes and the usual asynchronous serial frame. `SOURCES.md` names them. Nobody looks at sigrok's code to write them.

### sigrok as a second opinion, only in tests

Some tests compare messages with those of `sigrok-cli`, run as another program over the same capture. Using a program is not copying its code. If they differ, the specification decides.

### Own reader of `.sr`

It is a ZIP file with a text description and the samples. Reading a format does not use sigrok's code. A capture can come from anybody, so sizes and names are limited before anything is extracted.

### Separate result with parameters

Save protocol, channels, options and decoder version next to the annotations.

The result is the JSON of `logic decode --json`, with the SHA-256 of the capture. It is not stored in the session: it can always be repeated from the capture, and a closed session does not change.

### Decoding outside the daemon

The decoders run in the client, over a file. The daemon only gives a descriptor to read a capture of a session (`OpenCapture`), so a crafted file never reaches the process that owns the hardware. Glossa uses the same in `pc-309`.

### Rate warning at fewer than four samples per clock cycle

Conservative proposed limit; it warns but does not block.

## Risks / Trade-offs

- [Our decoders have mistakes that sigrok's already solved] → Compare both over synthetic, damaged and real captures before accepting them.
- [Clock stretching and glitches confuse the decoder] → Include them in the test captures and mark what is doubtful.
