# Design

## Context

The PRD lists 21 configuration lines, checked against the official kernel. The fork turns CAN off on purpose, so the request must justify it. A kernel build is heavy for this PC, which already lost an editor to a container build.

## Goals / Non-Goals

**Goals:**

- Our package has every option that the bridges need.
- Every option exists in the kernel version that Nura uses.

**Non-Goals:**

- Changing the device tree, the 5 V output or internal buses.

## Decisions

### Nothing made here is sent to Nura

[Its policy](https://docs.nura.eco/policies-and-processes/development/ai-policy.html) forbids contributions "created fully or in part by generative AI tools". The fragment, the text and the category for `kconfigcheck.toml` that this change planned would break it. If Germán opens a request, he writes everything himself. This also applies to submitting our packages to pmaports.

The policy of the sdm845-mainline fork was not found. Ask before sending anything there.

### Everything as a module

It does not increase the image or change anything for whoever does not use it, which is the main argument.

### Build the backup outside this PC if possible

Germán chooses between his homelab, a CI runner or this PC at night, with limits.

### Start from 7.3.7

The version that Nura installs today cannot be a USB host. Our package starts from the open request 10190, or from Nura's package once it is accepted.

### Do not wait for Nura

The backup package unblocks the rest of the stage. It is retired if Nura accepts the options.

## Risks / Trade-offs

- [Nura or the fork reject CAN] → Keep the backup and update it with each kernel version, whose cost is recorded.
- [An own kernel stays without security updates] → Compare it with Nura's in each release and warn when it is behind.
