# 0018. 1-Wire goes through netlink

- Status: accepted
- Date: 2026-12-28
- Decided by: Germán, with the plan of `pc-518-one-wire`
- Source: the design of that change. It adds one interface to those of [0001](0001-one-rust-daemon-owns-the-hardware.md).

## Context

Linux gives 1-Wire to programs in two ways. The files of `/sys` need root to search, and the one of a thermometer repeats a failed measurement up to five times. Interpres never runs as root and never repeats a command. The other way is netlink, where a program orders each reset, write and read.

## Decision

The daemon uses the netlink interface of 1-Wire, and none of the files that measure.

- It uses only the bus whose name the board says, in a GPIO device that already passed the check of the bridge. It asks for that name again before each use.
- It never uses the command of the kernel to search. With Linux 7.3.9 it leaves the bus locked, and disconnecting the board then stops all the USB of the computer until it restarts. Interpres searches with resets, writes and reads.
- Everything that is sent goes through the single authorization point, reading included.

## Consequences

- The daemon needs no other capability. A kernel without `CONFIG_W1_CON` has no 1-Wire here, and Interpres says so.
- Linux does not know the devices that Interpres finds, so it does not speak to them by itself.
- Another family of devices needs only a decoder.
