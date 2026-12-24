# Design

## Context

GTK 4.24 offers `snapshot()` and `GskPath`. The research recommends avoiding cairo because it does not reuse drawing nodes.

## Goals / Non-Goals

**Goals:**

- Cost proportional to screen width.

**Non-Goals:**

- Editing captures or displaying signals live during capture.

## Decisions

### Multilevel summary per channel

Store by block which channels were low and which were high at some moment; both at once means that there was an edge. Blocks have 16, 256, 4096… samples. Each pixel reads the largest blocks that fit in it, and every sample belongs to one pixel, so no pulse is lost.

Each sample is one byte for 8 channels or two for 16, and the summary adds 13 %. Up to 256 MiB of samples are kept; a longer capture is shown in part and says so.

### Build the summary outside the GTK thread

Show the available part and progress while it is built.

### Measured on the development PC (2026-12-24)

With 100 million samples of 8 channels, three of them noise, and a million annotations, in a window 1200 pixels wide and in a build without optimizations: 50 to 60 frames per second painting with the GPU, 32 to 60 without it, and 113 MB. Describing a frame takes up to 10 ms. The test always checks the description, and the frames when `GSK_RENDERER=gl` asks for the GPU, since painting without one depends on the computer.

A capture of 120 million samples through the daemon was whole on the screen 10.5 s after it started, also without optimizations, and Glossa used 227 MB at most.

### Gestures are tested at the controllers of GTK

The compositor of the tests has no mouse, keyboard or touch screen. The test emits the signals that GTK gives to the widget. A real touch screen is part of `op6-405`.

### Glossa receives the `.sr` by descriptor

It does not need permission to browse the session directory. It reads the file with the reader of `pc-307`.

## Risks / Trade-offs

- [The summary uses too much memory] → Limit it, store samples as bits and measure with the largest allowed capture.
