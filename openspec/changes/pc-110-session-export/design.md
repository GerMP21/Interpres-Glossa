# Design

## Context

The daemon has no access to the user's home. Internal hashes detect accidental change but do not prove who made the file.

## Goals / Non-Goals

**Goals:**

- Let the client check the file with standard commands.

**Non-Goals:**

- Encryption, digital signatures or uploading files.

## Decisions

### `tar.zst` format

It is standard on Linux and keeps names and dates. ZIP remains an alternative if Windows clients need it.

### The client provides the destination descriptor

The CLI creates the file in the home directory and the daemon writes to it, without broadening permissions.

### Print the package hash

`sesion.toml` cannot contain its own hash. The full file's hash is shown for sharing separately.

### The hashes are calculated when exporting

The files of a finished session do not change, and calculating them when closing would delay the next operation. The stored `sesion.toml` stays as it was.

### Verify without extracting

Reading the package as a stream needs no destination, so a malicious path or link has nowhere to go. The extensions of `tar` for long names are not interpreted, because Interpres does not need them.

## Risks / Trade-offs

- [The user believes the hash is a signature] → Documentation and output say "integrity", not "authenticity".
