# Tasks

## 1. Preparation

- [ ] 1.1 Document wiring, termination and measurement points; verify resistance and supply before connecting.
- [x] 1.2 Prepare J1939 and Modbus traffic with known results; verify first in Docker with fake buses.

## 2. Safety

- [ ] 2.1 Run the PRU-20 positive control; verify that the analyzer sees the normal-mode acknowledgment.
- [ ] 2.2 Run PRU-20 in listen-only; verify no TX edge for ten minutes of traffic.
- [ ] 2.3 Run PRU-21 from the CLI and D-Bus, plus PRU-22, PRU-23 and PRU-25; verify every rejection and record.

## 3. Use cases

- [ ] 3.1 Run CU-04 at three speeds; verify text and detected speed.
- [ ] 3.2 Run CU-06; verify values and faults match the generated traffic.
- [ ] 3.3 Run CU-07 against a simulated device; verify values and that a second master suspends reading.

## 4. Closure

- [ ] 4.1 Save the report with models, firmware and kernel; verify no required test is missing or failed.
