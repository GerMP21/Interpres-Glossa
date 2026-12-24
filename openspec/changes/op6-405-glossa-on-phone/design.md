# Design

## Context

The OnePlus 6 has an Adreno 630, for which Mesa has OpenGL and Vulkan. The slow case in the research was another chip. The PRD proposes at least 30 frames per second, to be confirmed by measuring.

## Goals / Non-Goals

**Goals:**

- Each published number says which phone, kernel, renderer and traffic it comes from.

**Non-Goals:**

- Redesigning screens or supporting Plasma Mobile.

## Decisions

### Same load test as `pc-203`

The results can be compared with the PC.

### The renderer is chosen by measuring

The one with the best worst case becomes the phone's default, and Settings can change it.

### Do not count a frame that was not drawn

Below 30 is a failed criterion, not a rounded result.

## Risks / Trade-offs

- [Heat lowers the speed after some minutes] → Measure for at least ten minutes and publish the beginning and the end.
