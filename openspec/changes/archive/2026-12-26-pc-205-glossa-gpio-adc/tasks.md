# Tasks

## 1. GPIO

- [x] 1.1 Create the line view; verify input, output, busy and unknown.
- [x] 1.2 Implement outputs and the persistent notice; verify leaving, releasing and a failed release; the daemon's tests already cover a client that dies.
- [x] 1.3 Connect the changes seen by repeated readings to the live log, because no known bridge announces edges; verify with a fake chip; the kernel check is in `pc-900`.

## 2. ADC

- [x] 2.1 Create readings; verify value, missing scale, saturation and function conflict.
- [x] 2.2 Add GPIO and ADC to `docs/glossa.md`; verify the relay flow with a fake chip, here and in the CI container.

## 3. Match the PRD of 2026-12-23

- [x] 3.1 Move the voltage and the ADC reference to the common settings; verify that each reading says which reference it used.
