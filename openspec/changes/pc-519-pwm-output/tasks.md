# Tasks

## 1. The daemon

- [x] 1.1 Add the protocol, its udev rule and its facts, with the channels that share their period; verify that a chip without a node is not offered and says why, that the chips of the computer are never listed, and with the test of `docs/bridges.md`.
- [x] 1.2 Speak with the node; verify the size of the structure and the numbers of the requests against `linux/pwm.h`, and each error of the kernel with the fake chip.
- [x] 1.3 Add `Round`, `Set` and `Release`; verify without permission, without voltage, without a session, limits, shared periods, a pin in use as GPIO, a difference when reading back and a timeout. Update `docs/api.md`.
- [x] 1.4 Release with the bus, the client and the service; verify that no path stops a signal with a period of 0, and that two signals of one client are both released if one fails.
- [x] 1.5 Describe the operations in the published format; verify with `just session-format`.

## 2. Clients and report

- [x] 2.1 Add the commands, with both kinds of units, `--hold`, `--json` and scripts; verify that the confirmation has the real values and the warning, the equivalent command, and that Ctrl+C stops the signal. Write `docs/protocols/pwm.md` with `just reference`.
- [x] 2.2 Add the page of Glossa and the notice on every page, in both languages; verify that moving a control sends nothing, at 360 and 1200 pixels with new pictures, and update `docs/glossa.md`.
- [x] 2.3 Show the signals in the report in both languages; verify that nothing says measured.

## 3. With the real drivers

- [x] 3.1 Add PWM to the case of the board; verify the servo signal, the shared period, and the end after killing the client and the daemon, with a kernel that has the node. No kernel older than 6.17 is installed here, so its absence is verified with the fake `/sys` of 1.1, and the case checks it if it finds such a kernel.

## 4. Manual and wiki

- [x] 4.1 Update `docs/safety.md`, the page of the board, what it can do, what it cannot, what was tested and both READMEs, and run `just wiki`; verify with `docs/check`, and give Germán the commands to publish it.

## 5. Together

- [ ] 5.1 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 5.2 On the bench, with nothing that moves: compare the period and the pulse of an LED signal with the FX2 analyzer, kill the client and the daemon, and put the computer to sleep; verify with a session of each one, and write the results in `what-was-tested.md`.
- [ ] 5.3 On the bench, a servo with its own supply; verify that it reaches both ends and stops when the client leaves.
