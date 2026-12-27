# Tasks

## 1. What the receiver does

- [ ] 1.1 Measure with the real receiver how long a sweep takes with 2, 26, 50 and 100 MHz, how it stops and what is seen when it is disconnected; verify that the limits of `design.md` match, or correct them there.
- [x] 1.2 Write the table of tuners and their typical ranges from public documentation; verify that `crates/SOURCES.md` names the document of each one and that a test covers every row.

## 2. Access

- [x] 2.1 Write ADR 0013 and correct every page that calls the analyzer the only exception, `CLAUDE.md` included; verify with `docs/check` and a search for "only exception".
- [x] 2.2 Add both receivers to the table of bridges, the protocol and the udev rule; verify with the tests of the table and the rules that another `0bda` device is rejected.
- [x] 2.3 Add the flag `radio_spectrum`, off, with its Cargo feature; verify that a request with the flag off names it and starts no program.
- [ ] 2.4 Add `rtl-sdr` as an optional dependency in the Arch and Alpine packages; verify with the tests of the packages and `just separation`.

## 3. Capture

- [x] 3.1 Write the program that answers as `rtl_test` and `rtl_power`, with its failures; verify that each failure of `design.md` can be asked for.
- [x] 3.2 Implement the description of the receiver, with unknown tuners and two receivers; verify with tests of each scenario.
- [x] 3.3 Implement the plan and its limits; verify that 1500 MHz is rejected with an FC0013 before measuring, and that no arguments have `-T` or `-D`.
- [x] 3.4 Implement the reader of sweeps as pure code, with the marks and the first sweep apart; verify with tests of cut, repeated, disordered and invalid rows.
- [x] 3.5 Implement the execution, the time limits and the stop; verify that no process stays alive, even if it ignores SIGTERM, and that another bus continues.
- [x] 3.6 Explain a busy receiver and the driver of television; verify both messages, and that nothing is unloaded nor stopped.

## 4. Session and live data

- [x] 4.1 Write and read `espectro-N.csv`, and record `radio.spectrum`; verify a complete, a stopped and a cut capture, and one after a crash.
- [x] 4.2 Define both in `docs/session-format/`, add a CC0 sample made by the test program and extend `tests/session-format/read.py`; verify with `just session-format`.
- [x] 4.3 Add the kind of stream `spectrum`, and document it in `docs/stream.md` and `docs/api.md`; verify that a slow client loses sweeps with a count and the file loses none.
- [x] 4.4 Add the spectrum to the report in both languages; verify that the levels are never called dBm and that the marks and limits appear.

## 5. Command line

- [x] 5.1 Add `radio show` and `radio spectrum`, with `--json`; verify the readable output, the exit codes and Ctrl+C.
- [x] 5.2 Write `docs/protocols/radio.md`, with the voltage of the antenna, false peaks, the group `rtlsdr` and what cannot be known, and run `just reference`; verify that the test of the documentation accepts its commands.

## 6. Glossa

- [x] 6.1 Make the screen with the ready ranges, start, stop and errors; verify at phone and laptop width with the test daemon.
- [x] 6.2 Draw the level, the maximum, the marks and the waterfall; verify with tests of the drawing and new reference pictures.
- [x] 6.3 Add the reading of a point, the keyboard and the list for screen readers; verify with the accessibility tests.
- [x] 6.4 Limit the sweeps in memory; verify the longest capture at an accelerated speed.
- [x] 6.5 Translate it to Spanish and describe it in `docs/glossa.md`; verify that no text lacks its translation.

## 7. Manual and wiki

- [x] 7.1 Write the guide `docs/guide/look-at-the-radio-spectrum.md` and update what it can do, what it cannot do, what to buy, what was tested, the glossary, the questions and both READMEs; verify with `docs/check`.
- [x] 7.2 Run `just wiki` and look at the changed pages; verify that every link works, and give Germán the commands to publish it.

## 8. Together

- [ ] 8.1 Run `just check`, and leave the containers, the packages and the VM to GitHub; verify that they pass there.
- [ ] 8.2 With the installed package and the real receiver, see a known FM station and a 433 MHz remote, disconnect the receiver during a capture, and check that Gqrx still opens it afterwards; verify with a session and its report, looked at by Germán.
