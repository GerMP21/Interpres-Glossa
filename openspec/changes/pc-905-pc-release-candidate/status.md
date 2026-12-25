# What is missing for the candidate

Written on 2026-12-25. A failed or missing safety test blocks it, without waivers.

## Safety tests

| Test | Proved without hardware | Missing |
|---|---|---|
| PRU-20: the adapter sends nothing, not even an acknowledgment | A virtual interface receives nothing from the daemon | A second CAN node and the analyzer (`pc-111`) |
| PRU-21: attempts to transmit on CAN and write by Modbus fail, from Glossa, the CLI and the network | The three refuse, in tests | The same on the bench (`pc-111`) |
| PRU-22: an adapter without listen-only mode is refused | Simulated adapter, and `vcan` with the normal program in a VM | An adapter that lacks it, if there is one |
| PRU-23: no internal bus can be opened | The real udev rules and service, in a VM | `tests/bench/check-internal-buses` with the package installed here, and on the phone (`op6-404`) |
| PRU-24: the network API refuses without a token, and does not listen outside the local network | Containers in isolated networks | Two real computers (`pc-505`) |
| PRU-25: every write is in `escrituras.log` | Simulated devices, and I2C of the kernel in a VM | The writes of the bench (`pc-016`) |

## Use cases

Every one works with simulated devices. With real ones, **none was tried**: CU-01, CU-02 and CU-05 need the MCP2221 and the CP2112; CU-03 the CH347; CU-04 a serial cable; CU-06 and CU-07 the bench of M1, and `field-6xx` for real machines; CU-08 and CU-09 a device that sends; CU-11 a second computer. CU-10 and CU-12 end when the rest does.

## Decisions of Germán

- Which key signs the packages, who keeps it and where its copy is.
- The result of the trademark search, and the approval to publish.

## Rehearsal of the build

Done on 2026-12-25 with the working tree, which is not the candidate. The tasks stay open until it is.

- `packaging/arch/build` ran twice with the same sources, with and without Glossa. **Every installed file of `interpres`, `interpres-cli` and `interpres-ch347-dkms` is identical, byte by byte.** The packages differ in `.BUILDINFO`, `.PKGINFO` and `.MTREE`, which name the packages of the container and the recipe, and those were different. Glossa was compiled once, so it was not compared.
- `just check`, `just docker-test`, `just phone-test`, `just library-test`, `just package-test` and `just vm-test` passed.
