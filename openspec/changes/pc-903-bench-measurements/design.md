# Design

## Context

The bridge table already distinguishes the source of each limit and the `unmeasured` state, so no specified behavior changes. The laptop also runs other programs that alter results.

## Goals / Non-Goals

**Goals:**

- Results that can be reproduced and compared between versions.

**Non-Goals:**

- Measurements on the OnePlus 6, which are in `op6-408`, or comparison with other brands.

## Decisions

### Report distribution, not only the best

Save median, 5th and 95th percentile, errors, transfer size and number of runs.

### Check with the logic analyzer

Clock frequency is measured on the wire; effective speed is measured from the client. They are different figures and are published separately.

### Conditions recorded with each result

Kernel, bridge firmware, power profile, load and program version. The measurement is refused if the system is already saturated.

### One thousand transactions without retries

One error fails the run. The result is kept and the cause investigated.

## Risks / Trade-offs

- [Laptop power management adds variation] → Repeat with a fixed power profile and publish both the condition and the spread.
- [The analyzer is not fast enough for high SPI speeds] → State its limit and leave those clock frequencies as `unmeasured`.
