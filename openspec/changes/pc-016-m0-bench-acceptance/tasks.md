# Tasks

## 1. Preparation

- [ ] 1.1 Write the parts list and wiring in `tests/bench/README.md`; verify each connection unpowered.
- [ ] 1.2 Implement the bench script; verify with simulators that it detects a wrong result.

## 2. Hardware

- [ ] 2.1 Run CU-01 and CU-02 with each bridge; verify a plausible temperature against a thermometer and a complete session.
- [ ] 2.2 Run CU-05; verify the relay or LED, compare the ADC with the multimeter and record the difference.
- [ ] 2.3 Test simultaneous GPIO and ADC with and without `gpio_mode_enforce`; verify and document the working configuration.
- [ ] 2.4 Unplug each bridge during a read; verify the error, a readable session and a running daemon.

## 3. Closure

- [ ] 3.1 Run PRU-23, PRU-25, `just check` and `just docker-test`; verify all pass and save the M0 report.
