# Tasks

## 1. Choice

- [x] 1.1 Compare isolated adapters for CAN and RS-485; verify isolation, listen-only, termination and direction in their documentation. *`docs/field/adapters.md`, from what each maker publishes. None has been measured.*
- [ ] 1.2 Decide with Germán which ones to buy and whether to design one; verify that the decision is in the roadmap.

## 2. Acceptance

- [ ] 2.1 Check continuity between both sides and the termination, unpowered; verify and photograph.
- [ ] 2.2 Repeat PRU-20 and PRU-22 with each adapter on the bench; verify zero transmitted edges.
- [ ] 2.3 Listen at 12 and 24 V on a simulated network with a bench supply; verify that nothing is lost for one hour.

## 3. Guide

- [ ] 3.1 Write the list, the wiring and what to do before connecting; verify each connector against its pinout with another person. *Written in `docs/field/adapters.md`. Another person has to check each connector.*
