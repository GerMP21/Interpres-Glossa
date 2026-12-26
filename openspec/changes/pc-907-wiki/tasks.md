# Tasks

## 1. Generator

- [x] 1.1 Write `docs/make-wiki` with unique names, rewritten links, pictures, `Home`, sidebar and footer; verify with the current manual that every link of `target/wiki` leads somewhere, and that two pages with the same name make it fail.
- [x] 1.2 Make it replace only its own files; verify with a local clone that a page written by hand stops it, that a page removed from the manual disappears, and that GitHub's default `Home.md` is replaced.
- [x] 1.3 Add `just wiki`, which prepares the clone, runs the generator and shows the changes without committing or sending, and run the generator in `just check` without a network; verify that a broken link makes `just check` fail.
- [x] 1.4 Add this change to `docs/roadmap.md` and `CLAUDE.md`, with the command; verify with `docs/check`.

## 2. What it is and what it can do

- [x] 2.1 Write "What it is" and "First ten minutes"; verify each command of the second against the simulated buses, from a clean installation in the container.
- [x] 2.2 Write "What it can do" and "What it cannot do, and why"; verify each line against `docs/requirements.md`, the safety rules and the list of what is not in the MVP.
- [x] 2.3 Write "What to buy"; verify each model against `docs/bridges.md`, and that experimental and unmeasured ones say so. No prices or shops.

## 3. With what

- [x] 3.1 Write "With nothing connected"; verify each command in the container without any bridge, and that what is off by default says how to turn it on.
- [x] 3.2 Write "With only a USB cable", with how to know which chip a board has; verify the chips against `docs/bridges.md` and what happens with one that is not in the list against the program.
- [x] 3.3 Write "With each adapter", one row for each, with links to its protocols; verify that no bridge of `docs/bridges.md` is missing.
- [x] 3.4 Extend `docs/check` with the bridges, the features that are off and the commands; verify that an invented chip, feature and command each make it fail.

## 4. How it works

- [x] 4.1 Write "The parts", with a diagram of the programs and who owns the hardware; verify it against `CLAUDE.md` and the services in `packaging/`.
- [x] 4.2 Write "The path of a write", from the button to the record; verify each step against the authorization point in the code and its tests.
- [x] 4.3 Write "Safety rules" and "What is recorded", for readers who do not program; verify them against `docs/security.md`, `docs/safety.md` and `docs/session-format/README.md`.

## 5. How to use it, and help

- [x] 5.1 Write the recipes "How do I", by goal and for Glossa and the CLI: find an I2C sensor, read a serial console, copy a flash memory, listen to CAN, see machinery faults, read Modbus, look at a signal, deliver a report and guide somebody remotely; verify each with simulated devices, and that the ones about machinery start with the safety guide.
- [x] 5.2 Add the pictures to `docs/images/` and the check against their references; verify that a different picture makes `docs/check` fail.
- [x] 5.3 Write "Troubleshooting" by symptom; verify that it covers every error code of `docs/errors.md` that a user can see, and that no answer says that a silent device is broken.
- [x] 5.4 Write "Questions", "Glossary" and "What was tested"; verify the last one against `docs/requirements.md` and the open bench tasks.

## 6. Publication

- [x] 6.1 Review the complete result for personal data, client data and promises without evidence; verify with a search for addresses, home paths and "tested".
- [ ] 6.2 Germán publishes the wiki from `target/wiki`; verify on GitHub that the sidebar, a link with an anchor, a picture and a diagram look right, and that only collaborators can edit.
- [ ] 6.3 Link the wiki from `README.md` and `docs/README.md`, and add publishing it to the steps of a release in `pc-905`; verify the links with the wiki already published.
