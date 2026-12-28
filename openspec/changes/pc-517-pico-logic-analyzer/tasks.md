# Tasks

## 1. The daemon

- [ ] 1.1 Describe each analyzer in the table and find the one of the board by its interface; verify that the FX2 gives the same arguments as before, that the port is never a serial port, and that 5 V is refused for the board only.
- [ ] 1.2 Check rates, samples and groups of channels before starting; verify each limit and one more, with one group and with both.
- [ ] 1.3 Add the limit of time to every capture; verify with a fake program that hangs, one that gives fewer samples and one that ends well without any.
- [ ] 1.4 Add the trigger to the request, the record and the arguments; verify a level in each group, repeated and unknown channels, the rates of triggers, a wait that ends, one that is stopped, and that the FX2 refuses it. Update `docs/api.md` and the published format, with `just session-format`.

## 2. Clients

- [ ] 2.1 Add `--trigger`, `--before` and `--wait` to the command and the scripts; verify the equivalent command and the exit codes, and update `docs/protocols/logic-analyzer.md` with `just reference`.
- [ ] 2.2 Add them to Glossa's form, with the time while it waits, in both languages; verify at 360 and 1200 pixels with new pictures, and that the FX2 does not show them.

## 3. With the real drivers

- [ ] 3.1 Add captures to the case of the board; verify every sample with one and two groups at 1, 10 and 100 MHz, a trigger with 0, 25 and 50% from before, two captures after a stopped one, and one while its I2C bus works.

## 4. Manual and wiki

- [ ] 4.1 Update `look-at-a-signal.md`, the page of the board, what it can do, what was tested and both READMEs, and run `just wiki`; verify with `docs/check`, and give Germán the commands to publish it.

## 5. Together

- [ ] 5.1 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 5.2 On the bench, capture the same known signal with the board and with the FX2, and an I2C message with a trigger; verify that both decode the same, and write the differences in `what-was-tested.md`.
