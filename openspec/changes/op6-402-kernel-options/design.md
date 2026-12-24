# Design

## Context

The PRD lists 21 configuration lines, checked against the official kernel. The fork turns CAN off on purpose, so the request must justify it. A kernel build is heavy for this PC, which already lost an editor to a container build.

## Goals / Non-Goals

**Goals:**

- The same fragment serves the merge request and the backup.
- Every option exists in the kernel version that Nura uses.

**Non-Goals:**

- Changing the device tree, the 5 V output or internal buses.

## Decisions

### Germán opens the merge request

It is public and carries his name. The text and the change are prepared here, and nothing is sent for him.

### Everything as a module

It does not increase the image or change anything for whoever does not use it, which is the main argument.

### Build the backup outside this PC if possible

Germán chooses between his homelab, a CI runner or this PC at night, with limits.

### Do not wait for Nura

The backup package unblocks the rest of the stage. It is retired if Nura accepts the options.

## Risks / Trade-offs

- [Nura or the fork reject CAN] → Keep the backup and update it with each kernel version, whose cost is recorded.
- [An own kernel stays without security updates] → Compare it with Nura's in each release and warn when it is behind.
