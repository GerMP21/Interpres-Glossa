# Design

## Context

Version 0.1 in the PRD requires M0 to M6. This PC covers M0 to M3 and the software of M5; M4 and M6 depend on the phone and on real machines.

## Goals / Non-Goals

**Goals:**

- A binary that can be linked to an exact tag and evidence.

**Non-Goals:**

- Publishing without Germán's approval, supporting the phone or operating on real machinery.

## Decisions

### Fixed order: build, test, sign, publish

The packages tested are exactly those signed; nothing is rebuilt afterwards.

### Safety tests have no exceptions

A failure cancels the candidate and creates another number after correction.

### Publishing is a separate step

It requires the trademark search and Germán's explicit approval.

## Risks / Trade-offs

- [A signing key kept only on this laptop is lost] → Decide on custody and backup before signing the first package.
- [Reproducibility differs between machines] → Compare two clean builds and document any remaining differences.
