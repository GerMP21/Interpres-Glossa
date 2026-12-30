# Tasks

## 1. Decision and boards

On 2026-12-30 Germán decided to build with a fake board before 1.2, which stays pending until the two boards are connected.

- [x] 1.1 Ask Germán to accept `helpers/lora-reader` under GPL-3.0-only, and write the decision record; verify that the table of licenses of `CLAUDE.md` has the row. Without it, this change stops here.
- [ ] 1.2 With the two boards and their antennas, installed by Germán with the official tools and the region that they confirmed, find out whether a board with its transmission off still receives, whether opening the port restarts it, and what it sends in the first minute; verify that `design.md` says the results and the version of the firmware.

## 2. The helper

- [x] 2.1 Create `helpers/lora-reader` outside the workspace, with its license, its `Cargo.lock` and its check of dependencies; verify with `reuse lint` and `just separation` that nothing else depends on it.
- [x] 2.2 Read the messages, also with debug text in between, cut ones and lengths that are not valid; verify with a fake board.
- [x] 2.3 Give only the known fields; verify with a board that sends keys, texts and positions that none of them, nor any part, leaves the helper.
- [x] 2.4 Limit the orders to the two of `design.md`; verify that every order of the type gives the expected bytes, and that the definitions have no message to send a packet.

## 3. Daemon

- [x] 3.1 Add the flag `lora_sensors`, off, with its Cargo feature; verify that a request with the flag off names it and opens nothing.
- [x] 3.2 Open the port, start the helper without privileges and stop it; verify that it has no other descriptor nor capability, that no process stays alive, and that another device in the port is explained.
- [x] 3.3 Choose nodes and write `sensores-lora-N.jsonl`; verify that the identifier and the values of a node that was not chosen appear in no file of the session nor in the log of the daemon.
- [x] 3.4 Define the file in `docs/session-format/` with a CC0 sample, extend `tests/session-format/read.py`, and document the interface in `docs/api.md` and `docs/stream.md`; verify with `just session-format`.
- [x] 3.5 Add the nodes to the report in both languages; verify that the notice about the transmission appears.

## 4. Packages

- [ ] 4.1 Add the package `interpres-lora-reader` for Arch and Alpine; verify with the tests of the packages that the rest works without it, and that the error says what to install.

## 5. Command line

- [x] 5.1 Add `lora show` and `lora sensors`, with `--save`, `--time` and `--json`; verify the output, the exit codes and Ctrl+C.
- [x] 5.2 Write `docs/protocols/lora.md`, with the antenna, the region, the transmission and what cannot be heard, and run `just reference`; verify that the test of the documentation accepts its commands.

## 6. Glossa

- [x] 6.1 Make the screen with the state of the board, the nodes, the choice and the errors; verify at 360 and 1200 pixels with new reference pictures.
- [x] 6.2 Verify it with the accessibility tests, translate it to Spanish and describe it in `docs/glossa.md`; verify that no text lacks its translation.

## 7. Manual and wiki

- [x] 7.1 Write the guide `docs/guide/receive-lora-sensors.md`, with how to prepare both boards, and update what it can do, what it cannot do, what to buy, what was tested, the glossary, the questions and both READMEs with the notice of the trademark; verify with `docs/check`.
- [x] 7.2 Run `just wiki` and look at the changed pages; verify that every link works, and give Germán the commands to publish it.

## 8. Together

- [ ] 8.1 Run `just check`, and leave the containers, the packages and the VM to GitHub; verify that they pass there.
- [ ] 8.2 With one board as a sensor with a BME280 and the other one connected to the computer, compare the values with those of the same BME280 read by I2C, disconnect the board during a reception, and look at the session and its report; verify that nothing of other nodes is in them.
