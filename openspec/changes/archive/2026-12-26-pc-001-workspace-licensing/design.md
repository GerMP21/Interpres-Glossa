# Design

## Context

The directory only holds the three PDFs, project notes and OpenSpec. The PC has stable Rust, GTK 4.24.2 and libadwaita 1.10.0, and usually has little free memory for builds.

## Goals / Non-Goals

**Goals:**

- A file without a license or an incompatible dependency fails the local check.
- Building the daemon and CLI does not require building GTK.

**Non-Goals:**

- Publishing the repository or choosing the final product name.
- Choosing the documentation license, which is still open.

## Decisions

### Keep `glossa` out of `default-members`

`cargo build` covers only the daemon, CLI and libraries; Glossa builds with `-p glossa`. Two workspaces were rejected because they would duplicate `Cargo.lock`.

### Allow-list licenses in `cargo deny`

MIT, Apache-2.0, BSD, ISC, Unicode, LGPL and GPL-3.0-or-later are allowed. GPL-3.0-only and GPL-2.0-only are rejected so a dependency cannot silently change the binary's license.

### Put all checks behind `just check`

The PC and CI run the same command. Putting the logic in CI YAML was rejected because it could not run offline.

## Risks / Trade-offs

- [The PDFs have no defined license, so `reuse lint` fails] → Declare them in `REUSE.toml` as copyrighted by Germán without granting a license he did not choose.
- [Builds exhaust memory] → Cap cargo jobs in `.cargo/config.toml` and measure before raising the cap.
