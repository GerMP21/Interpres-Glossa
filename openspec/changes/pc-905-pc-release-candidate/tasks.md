# Tasks

## 1. Preparation

- [x] 1.1 Review dependencies, licenses and flags; verify `just check`, `SOURCES.md` and safe defaults in the package.
- [ ] 1.2 Write the release notes with changes, measurements, known limits and pending items; verify that every figure cites a measurement.

## 2. Verification

- [ ] 2.1 Build in a clean chroot twice; verify hashes or document the differences.
- [ ] 2.2 Run `just docker-test`, `just vm-test` and the complete bench with the built packages; verify zero failures.
- [ ] 2.3 Run PRU-20 to PRU-25; verify all pass and save the evidence.
- [ ] 2.4 Go through CU-01 to CU-12 on this PC; verify each one or record exactly what depends on the phone or field.

## 3. Candidate

- [ ] 3.1 Create the tag and sign the packages with the key Germán chooses; verify the signature on another system.
- [ ] 3.2 Present the evidence and the trademark search result to Germán; verify there is explicit approval before publishing anything.
- [ ] 3.3 Run `just wiki`, and Germán publishes the result from `target/wiki`; verify that the footer of the wiki has the version of the tag.
