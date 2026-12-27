# Tasks

## 1. Rules

- [x] 1.1 Write the decision record that completes ADR 0010, and correct rule 2 of `CLAUDE.md`, `docs/guide/the-safety-rules.md`, `docs/safety.md` and `docs/security.md`; verify with `docs/check` that every page says that listening first is for serial lines.

## 2. Decoder

- [x] 2.1 Build requests and validate responses of Modbus TCP, and name the guide in `SOURCES.md`; verify with the example of the guide, and with responses of another transaction, protocol, length, unit and function.
- [x] 2.2 Go through every request that the types allow; verify that no output has a function other than 01 to 04.

## 3. Daemon

- [x] 3.1 Add the polkit action and its permission for one client, address, port and unit; verify that without it, or with another device, no connection is opened.
- [x] 3.2 Connect, ask and close, with the limits of `design.md`; verify with a server of the tests that answers, refuses, is silent, is late, cuts the message and closes, and that the request is sent only once in each case.
- [x] 3.3 Reject a second client, a short interval and the flag off; verify that the server receives nothing.
- [x] 3.4 Record each request before it is sent; verify with a session that cannot be written that the server receives nothing.
- [x] 3.5 Document the method in `docs/api.md`, and the transport in `docs/session-format/` with a CC0 sample; verify with `just session-format`.

## 4. Command line

- [x] 4.1 Add `modbus tcp read`, with `--unit`, `--map`, `--every` and `--json`; verify the output, the exit codes and Ctrl+C.
- [x] 4.2 Document it in `docs/protocols/modbus.md` and run `just reference`; verify that the test of the documentation accepts its commands.

## 5. Glossa

- [x] 5.1 Make the screen with the warning, the table, the maps and the repeated reading; verify at 360 and 1200 pixels with new reference pictures, and that leaving it closes the connection.
- [x] 5.2 Verify it with the accessibility tests, translate it to Spanish and describe it in `docs/glossa.md`; verify that no text lacks its translation.

## 6. Manual and wiki

- [x] 6.1 Update the guide `read-modbus.md`, what it can do, what it cannot do, what it does with nothing connected, what was tested, the questions and both READMEs; verify with `docs/check`.
- [x] 6.2 Run `just wiki` and look at the changed pages; verify that every link works, and give Germán the commands to publish it.

## 7. Together

- [ ] 7.1 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 7.2 Read a real device with the written permission of its owner, and compare the values with its display; verify with the session and its report, looked at by Germán.
