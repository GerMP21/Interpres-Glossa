# Tasks

## 1. The daemon

- [ ] 1.1 Turn the reason for the lack of edges into a fact with both cases; verify that the texts of the MCP2221 and the CP2112 do not change, and that a bridge with edges needs its file of losses.
- [ ] 1.2 Read edges with one request for all the lines and a buffer of 1024; verify order, directions, a busy line, a kept line, an own output and a disconnection with the fake chip.
- [ ] 1.3 Count both kinds of losses; verify gaps in one and in two lines, a counter that starts over zero, one that grows without any edge, and a missing file.
- [ ] 1.4 Add the live record and `WatchEdges`; verify with two clients, one of them stopped, and update `docs/api.md` and `docs/stream.md`.

## 2. Sessions and report

- [ ] 2.1 Record the edges and describe them in the published format; verify with `just session-format`, a recovery after a crash and a full disk.
- [ ] 2.2 Show them in the report in both languages; verify the three losses and the notice, and that no frequency appears.

## 3. Clients

- [ ] 3.1 Add the command, with `--json` and `--duration`, also in scripts; verify exit codes and that the periodic reading is not called edges, and update `docs/protocols/gpio.md` with `just reference`.
- [ ] 3.2 Add the list to Glossa in both languages; verify 1,000 edges per second without slowing the window, at 360 and 1200 pixels with new pictures, and update `docs/glossa.md`.

## 4. With the real drivers

- [ ] 4.1 Extend `tests/vm/cases/5-gpio` with `gpio-sim`, and the case of the board with its emulator; verify the hundred pulses, a full buffer and `edges_lost`.

## 5. Manual and wiki

- [ ] 5.1 Update RF-13 in `docs/requirements.md`, the guide and both READMEs if they mention it, and run `just wiki`; verify with `docs/check`, and give Germán the commands to publish it.

## 6. Together

- [ ] 6.1 Run `just check`, and leave the containers and the VM to GitHub; verify that they pass there.
- [ ] 6.2 On the bench, compare the number of edges of a known signal with the FX2 analyzer, at growing speeds until some are lost; verify with a session of each speed, and write the highest one without losses.
