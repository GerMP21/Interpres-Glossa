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
- [The battery of this laptop reports 0 V and 0 W, seen on 2026-12-25, so it cannot measure consumption] → Use a meter at the plug, or measure it only on the phone in `op6-408`.

- The tests of 1.1 covered the two modules of the tool, but its main program did not compile until 2026-12-25: `check-alpine` noticed. The tests now include it whole and run it for I2C and SPI, from the arguments to the file. **CAN, UART and the logic analyzer are compiled but were never run from this tool.**
- The test under load only runs where it can use every processor. In a container limited to one of eight it cannot make the computer busy.
