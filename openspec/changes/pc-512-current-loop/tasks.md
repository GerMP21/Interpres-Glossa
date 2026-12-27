# Tasks

## 1. Calculation

- [x] 1.1 Calculate the current, the state, the value and the uncertainty in `interpres-decoders`, with the sources in `SOURCES.md`; verify with tests of each side of every limit, inverted ranges, saturation and an unknown reference.
- [x] 1.2 Read the file of sensors, with an example in `docs/protocols/`; verify that the example is valid and that each error names the sensor and the line.

## 2. Command line

- [x] 2.1 Add `loop read` for an input of the MCP2221 and of an ADS1115, with `--resistor`, `--tolerance`, `--range`, `--sensors`, `--every` and `--json`; verify the output, the exit codes, the warning of the resistor and Ctrl+C.
- [x] 2.2 Repeat with gaps; verify with an input that fails in the middle.

## 3. Session and report

- [x] 3.1 Record the settings with `DeclareLoop`, which sends nothing, document it in `docs/api.md`, define it in `docs/session-format/` with a CC0 sample, and extend `tests/session-format/read.py`; verify with `just session-format`.
- [x] 3.2 Show the loops in the report in both languages; verify that a corrected resistor changes the result and that both settings are visible.

## 4. Glossa

- [x] 4.1 Add the loop to the page of analog inputs and to the ADS1115; verify at 360 and 1200 pixels with new reference pictures of the normal, fault, open and saturated states.
- [x] 4.2 Verify it with the accessibility tests, translate it to Spanish and describe it in `docs/glossa.md`; verify that no text lacks its translation.

## 5. Manual and wiki

- [x] 5.1 Write `docs/protocols/current-loop.md`, which starts with how to connect it without damage, and run `just reference`; verify that the test of the documentation accepts its commands.
- [x] 5.2 Update the safety page, what it can do, what it cannot do, what to buy, what was tested, the glossary and both READMEs; verify with `docs/check`.
- [x] 5.3 Run `just wiki` and look at the changed pages; verify that every link works, and give Germán the commands to publish it.

## 6. Together

- [ ] 6.1 Run `just check`, and leave the containers to GitHub; verify that they pass there.
- [ ] 6.2 On the bench, with a current source or a sensor of 4 to 20 mA out of service, measure 3.5, 4, 12, 20 and 21 mA with a multimeter in series, and open the loop; verify with the session, and write the differences in `what-was-tested.md`.
