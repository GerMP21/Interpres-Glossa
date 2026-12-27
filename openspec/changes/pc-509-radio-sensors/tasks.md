# Tasks

## 1. What the program does

- [ ] 1.1 With the real receiver, measure how long `rtl_433` takes to stop, what it prints when it is disconnected or busy, and which rate hears more in 915 MHz, keeping only counts and no messages; verify that the table and the rate of `design.md` match, or correct them there.
- [x] 1.2 Write the list of measurements with their unit, from the public documentation of the format; verify that `crates/SOURCES.md` names it and that a test covers each one.

## 2. Access

- [x] 2.1 Write the decision record and correct the pages that list the programs of the exception; verify with `docs/check`.
- [x] 2.2 Add the flag `radio_sensors`, off, with its Cargo feature; verify that a request with the flag off names it and starts no program.
- [ ] 2.3 Add `rtl_433` as an optional dependency in the Arch and Alpine packages; verify with the tests of the packages, and that `just separation` also looks for it.

## 3. Reception

- [x] 3.1 Make the fake program answer as `rtl_433`, with its failures; verify that each one of `design.md` can be asked for.
- [x] 3.2 Read the messages as pure code; verify with tests of a sensor, a remote, an unknown field, a value that is not a number, a cut line and a message without a check.
- [x] 3.3 Run it with its limits and stop it; verify the arguments, that no process stays alive, and that a computer with a configuration of `rtl_433` in every place does not change them.
- [x] 3.4 Reject two receivers, a frequency out of range and a spectrum in progress; verify that nothing starts.
- [ ] 3.5 Read the output of the real `rtl_433` with codes of `-y`; verify in the container.

## 4. Session and live data

- [x] 4.1 Choose sensors and write `sensores-radio-N.jsonl`; verify that the identifier and the values of a sensor that was not chosen appear in no file of the session nor in the log of the daemon.
- [x] 4.2 Define the file and the operation in `docs/session-format/`, with a CC0 sample, and extend `tests/session-format/read.py`; verify with `just session-format`.
- [x] 4.3 Add the kind of stream and document it in `docs/stream.md` and `docs/api.md`; verify that the network API gives only the chosen sensors.
- [x] 4.4 Add the sensors to the report in both languages; verify that the marks and limits appear.

## 5. Command line

- [x] 5.1 Add `radio sensors`, with `--save MODEL/ID`, `--time` and `--json`; verify the output, the exit codes and Ctrl+C.
- [x] 5.2 Document it in `docs/protocols/radio.md` and run `just reference`; verify that the test of the documentation accepts its commands.

## 6. Glossa

- [x] 6.1 Make the list, the bands, the choice and the errors on a page of its own for the receiver; verify at 360 and 1200 pixels with the test daemon and new reference pictures.
- [x] 6.2 Limit the sensors in memory; verify with a thousand different ones.
- [x] 6.3 Verify it with the accessibility tests, translate it to Spanish and describe it in `docs/glossa.md`; verify that no text lacks its translation.

## 7. Manual and wiki

- [x] 7.1 Write the guide `docs/guide/read-radio-sensors.md` and update what it can do, what it cannot do, what was tested, the glossary, the questions and both READMEs; verify with `docs/check`.
- [x] 7.2 Run `just wiki` and look at the changed pages; verify that every link works, and give Germán the commands to publish it.

## 8. Together

- [ ] 8.1 Run `just check`, and leave the containers, the packages and the VM to GitHub; verify that they pass there.
- [ ] 8.2 With the real receiver, hear a sensor that Germán owns, compare its values with its display, save only that one and look at the session and its report; verify that nothing of other sensors is in them.
